//! One finished video into Drive: the upload and its checks, the folders, the prompt file, the record, the references,
//! the index sheet, resumable pieces, retries, the daily byte counter and when a job gives up. Against the fake Google;
//! each test works the archive one turn at a time.

mod common;

use std::time::Duration;

use common::drive::*;
use common::google::*;
use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::auth::Role;
use takes_server::drive;

/// The `_index` sheet's header row: the last column holds the video's short id, so its one row can be found again.
const HEADER: [&str; 6] = ["Link", "Prompt", "Model", "Editor", "Created", "Id"];

fn link(id: &str) -> String {
    format!("https://drive.google.com/file/d/{id}/view")
}

/// The project's `_index` sheet.
fn index_sheet(g: &FakeGoogle, project: &str) -> File {
    g.child(&g.child(&g.archive_root().id, project).id, "_index")
}

/// The rows of the project's `_index` sheet whose Id cell (the last column) is the video's short id.
fn index_rows(g: &FakeGoogle, project: &str, v: &Video) -> Vec<Vec<String>> {
    index_sheet(g, project).rows.into_iter().filter(|r| r.get(5) == Some(&v.short)).collect()
}

/// The video's Created cell: when the request was made, in the team's calendar (UTC in these tests).
async fn created_cell(t: &TestApp, v: &Video) -> String {
    sqlx::query_scalar("SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') FROM generations WHERE id = $1").bind(v.id).fetch_one(&t.db).await.unwrap()
}

/// The video's folder: `<root>/<project>/<month>/<day>/<stamp>_seedance25_<editor>_<short>`, found by its short id.
fn video_folder(g: &FakeGoogle, project: &str, v: &Video) -> File {
    let p = g.child(&g.archive_root().id, project);
    let mut found = Vec::new();
    for month in g.children(&p.id).into_iter().filter(|f| f.mime == FOLDER && f.name.len() == 7) {
        for day in g.children(&month.id).into_iter().filter(|f| f.mime == FOLDER) {
            found.extend(g.children(&day.id).into_iter().filter(|f| f.name.ends_with(&format!("_{}", v.short))));
        }
    }
    assert_eq!(found.len(), 1, "one folder for {}", v.short);
    found.remove(0)
}

/// Sets when the request was made (the folders and the index follow it).
async fn made_at(t: &TestApp, v: &Video, utc: &str) {
    sqlx::query("UPDATE generations SET created_at = $2::timestamptz WHERE id = $1").bind(v.id).bind(utc).execute(&t.db).await.unwrap();
}

/// Windows can make a folder of this name (Drive for desktop syncs the archive to PCs): no character it refuses, no
/// space or dot at the end, no space at the start, and not a name it keeps for a device (CON, NUL, COM1 ..., with or
/// without an extension, whatever the case).
fn windows_keeps(name: &str) -> bool {
    let stem: Vec<char> = name.split('.').next().unwrap_or("").trim_end().to_uppercase().chars().collect();
    let stem_text: String = stem.iter().collect();
    let numbered = stem.len() == 4 && (stem_text.starts_with("COM") || stem_text.starts_with("LPT")) && (stem[3].is_ascii_digit() || "¹²³".contains(stem[3]));
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem_text.as_str()) || numbered;
    !name.is_empty()
        && !device
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name.starts_with(' ')
        && !name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
}

#[test]
fn names_are_cleaned_for_drive_and_windows() {
    use drive::{clean_name, word};
    assert_eq!(clean_name("  a\tb\n c  ", 100, "x"), "a b c");
    assert_eq!(clean_name("a<b>c:d\"e/f\\g|h?i*j", 100, "x"), "a b c d e f g h i j");
    assert_eq!(clean_name(" . a . ", 100, "x"), "a");
    assert_eq!(clean_name("...", 100, "Project"), "Project");
    assert_eq!(clean_name("\u{7}\u{1b}", 100, "Project"), "Project");
    assert_eq!(clean_name("Café ☕ — 東京", 100, "x"), "Café ☕ — 東京");
    assert_eq!(clean_name("ab cd", 4, "y"), "ab c");
    assert_eq!(clean_name(&"x".repeat(150), 100, "y").chars().count(), 100);
    for raw in ["CON", "con", "Nul", "PRN", "aux", "COM1", "lpt9", "COM¹", "CON.txt", "nul.tar.gz", "Lpt1 .x", "  CON  ", "con."] {
        let clean = clean_name(raw, 100, "Project");
        assert!(windows_keeps(&clean), "{raw:?} -> {clean:?}");
        assert!(clean.to_lowercase().contains(&raw.trim().trim_end_matches('.').split(['.', ' ']).next().unwrap().to_lowercase()), "{raw:?} -> {clean:?}");
    }
    for fine in ["CONTRACT", "Console", "COM10", "LPT", "nullable", "My CON", "a.con"] {
        assert_eq!(clean_name(fine, 100, "x"), fine, "{fine:?} is a name Windows keeps as it is");
        assert!(windows_keeps(fine), "{fine:?}");
    }
    assert_eq!(word("Seedance-2.5", 30, "model"), "seedance25");
    assert_eq!(word("Sara-Jane", 30, "editor"), "sarajane");
    assert_eq!(word("", 30, "editor"), "editor");
    assert_eq!(word("--", 30, "editor"), "editor");
    assert_eq!(word("Abcdefgh", 3, "x"), "abc");
}

#[tokio::test]
async fn a_finished_video_goes_up_checked_and_the_app_learns_only_that_it_is_archived() {
    let logs = Logs::capture();
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let prompt = "A golden retriever runs along a beach at dawn";
    // 700 000 bytes: above the one-request size (256 KiB in the tests), so it goes up in three resumable pieces
    let v = finished(&t, &a, &p, prompt, &bytes(700_000, 7)).await;
    let before = cursor(&t).await;
    assert_eq!(archive_due(&t).await, 1);

    let folder = video_folder(&g, "Spring Ads", &v);
    let mp4 = g.child(&folder.id, &v.mp4());
    assert!(mp4.bytes == v.bytes, "Drive holds the server's original");
    assert_eq!(mp4.mime, "video/mp4");
    assert_eq!(mp4.md5.as_deref(), Some(md5_hex(&v.bytes).as_str()));
    // the prompt is its description and its search text, so Drive search finds it
    assert_eq!(mp4.description.as_deref(), Some(prompt));
    assert_eq!(mp4.search_text.as_deref(), Some(prompt));
    // resumable: three pieces, never carrying the token, each starting where Drive stood
    assert_eq!(g.count(Kind::UploadStart), 1);
    assert_eq!(g.count_named(Kind::UploadPiece, &v.mp4()), 3);
    assert!(g.calls().iter().filter(|c| matches!(c.kind, Kind::UploadPiece | Kind::UploadStatus)).all(|c| !c.authorized), "the upload address got the token");
    assert_eq!((g.range_mismatches(), g.bad_pieces()), (0, 0));

    // Drive's MD5 was checked, then the original, the generation and the job were marked in one transaction
    let arch = archived(&t, v.id).await;
    assert!(arch.generation && arch.output && arch.same_moment, "{arch:?}");
    assert_eq!(arch.drive_id.as_deref(), Some(mp4.id.as_str()));
    assert_eq!(arch.drive_md5.as_deref(), Some(md5_hex(&v.bytes).as_str()));
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt, j.video_id.as_deref(), j.folder_id.as_deref()), (1, 0, Some(mp4.id.as_str()), Some(folder.id.as_str())));
    assert!(j.prompt_id.is_some() && j.json_id.is_some() && j.refs_done && j.indexed, "{j:?}");

    // the app learns `archived` through its changes, and never a Drive link or id
    let page = changes(&t, &a, before).await;
    let gens = page["generations"].as_array().unwrap();
    assert_eq!(gens.len(), 1, "{page}");
    assert_eq!(gens[0]["id"], v.id.to_string());
    assert_eq!(gens[0]["archived"], true);
    assert!(gens[0]["seq"].as_i64().unwrap() > before);
    let text = page.to_string();
    for id in [&mp4.id, &folder.id, &g.archive_root().id] {
        assert!(!text.contains(id.as_str()), "a Drive id reached the app: {text}");
    }
    assert!(!text.contains("drive.google.com"), "{text}");
    for key in all_keys(&page) {
        assert!(!key.contains("drive"), "the key {key} reached the app");
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} reached the app");
        }
    }
    // nor through the one-video answer the command line uses
    let (s, one) = t.get(Some(&a.token), &format!("/v1/generations/{}", v.id)).await;
    assert_eq!(s, StatusCode::OK, "{one}");
    assert!(!one.to_string().contains(&mp4.id) && !one.to_string().contains("drive.google.com"), "{one}");

    // the bytes sent today were counted
    let sent: i64 = g.files().iter().filter(|f| f.md5.is_some()).map(|f| f.bytes.len() as i64).sum();
    assert_eq!(today_bytes(&t).await.map(|b| b.0), Some(sent));
    let refresh = g.refresh_tokens().pop().unwrap();
    let access = g.access_tokens();
    let mut secrets = vec![("refresh token", refresh.as_str()), ("client secret", CLIENT_SECRET)];
    secrets.extend(access.iter().map(|a| ("access token", a.as_str())));
    assert_no_secret(&logs.text(), &secrets, "the logs");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_folders_follow_the_team_time_zone() {
    // UTC+14: 23:30 UTC on 31 January is 13:30 on 1 February there
    let (t, g) = connected_app(|c| c.budget_tz = "Pacific/Kiritimati".to_string()).await;
    let a = t.user("sara", Role::Editor).await;
    sqlx::query("UPDATE users SET name = 'Sara Lopez' WHERE id = $1").bind(a.id).execute(&t.db).await.unwrap();
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(5000, 8)).await;
    made_at(&t, &v, "2026-01-31 23:30:00+00").await;
    archive_due(&t).await;
    let name = format!("2026-02-01_1330_seedance25_sara_{}", v.short);
    let folder = g.at(&["Tavio Generator Archive", "Spring Ads", "2026-02", "2026-02-01", &name]);
    assert_eq!(folder.mime, FOLDER);
    // the index's Created column follows it too; the record's times stay UTC
    let sheet = g.child(&g.at(&["Tavio Generator Archive", "Spring Ads"]).id, "_index");
    assert_eq!(sheet.rows[1][4], "2026-02-01 13:30");
    assert_eq!(sheet.rows[1][3], "Sara Lopez");
    let record: Value = serde_json::from_slice(&g.child(&folder.id, &format!("{}.json", v.short)).bytes).unwrap();
    assert_eq!(record["times"]["created"], "2026-01-31T23:30:00Z");
    // only the month and day of the team's calendar exist: nothing under January
    assert!(g.named(&g.at(&["Tavio Generator Archive", "Spring Ads"]).id, "2026-01").is_empty());
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_prompt_file_the_record_and_the_index_row() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    // a prompt that a spreadsheet would read as a formula
    let prompt = "=HYPERLINK(\"http://x.example\",\"click\") a cat leaps over a fence";
    let v = finished(&t, &a, &p, prompt, &bytes(4000, 9)).await;
    archive_due(&t).await;
    let folder = video_folder(&g, "Spring Ads", &v);

    // <short>_prompt.txt holds the prompt as it was typed
    let txt = g.child(&folder.id, &format!("{}_prompt.txt", v.short));
    assert_eq!(String::from_utf8(txt.bytes.clone()).unwrap(), prompt);
    assert_eq!(txt.mime, "text/plain");

    // <short>.json: the settings, the times, the editor, the video's link; no cost, no price and no provider
    let raw = g.child(&folder.id, &format!("{}.json", v.short));
    assert_eq!(raw.mime, "application/json");
    let record: Value = serde_json::from_slice(&raw.bytes).unwrap();
    let mp4 = g.child(&folder.id, &v.mp4());
    assert_eq!(record["id"], v.short.as_str());
    assert_eq!(record["prompt"], prompt);
    assert_eq!(record["project"], "Spring Ads");
    assert_eq!(record["editor"], "sara");
    assert_eq!(record["model"], "seedance-2.5");
    assert_eq!(record["video"]["file"], v.mp4().as_str());
    assert_eq!(record["video"]["link"], link(&mp4.id).as_str());
    assert!(record["settings"].is_object() && record["times"]["created"].is_string() && record["times"]["finished"].is_string(), "{record}");
    for key in all_keys(&record) {
        for bad in FORBIDDEN_KEYS.iter().chain(&["usd", "spent", "held", "charge"]) {
            assert!(!key.to_lowercase().contains(bad), "the record has the key {key}: {record}");
        }
    }
    let text = raw.bytes.iter().map(|b| *b as char).collect::<String>();
    for bad in [PROVIDER, TASK_ID, "0.42", "fake-0"] {
        assert!(!text.contains(bad), "the record holds {bad}: {text}");
    }

    // one `_index` row under the header, every value written RAW so the "=" prompt stays text
    let project = g.child(&g.archive_root().id, "Spring Ads");
    let sheet = g.child(&project.id, "_index");
    assert_eq!(sheet.mime, SHEET);
    assert_eq!(sheet.rows.len(), 2, "{:?}", sheet.rows);
    assert_eq!(sheet.rows[0], HEADER.map(String::from).to_vec());
    let created: String =
        sqlx::query_scalar("SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') FROM generations WHERE id = $1").bind(v.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(sheet.rows[1], vec![link(&mp4.id), prompt.to_string(), "seedance-2.5".to_string(), "sara".to_string(), created, v.short.clone()]);
    let appends = g.appends();
    assert_eq!(appends.len(), 2);
    assert!(appends.iter().all(|(_, option, _)| option.as_deref() == Some("RAW")), "{appends:?}");
    // a second video adds one row and no second header or sheet
    let w = finished(&t, &a, &p, "a dog", &bytes(4000, 10)).await;
    archive_due(&t).await;
    let sheet = g.child(&project.id, "_index");
    assert_eq!(sheet.rows.len(), 3);
    assert_eq!(sheet.rows[2][0], link(&g.child(&video_folder(&g, "Spring Ads", &w).id, &w.mp4()).id));
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_first_try_adds_its_index_row_without_reading_the_sheet() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(3000, 145)).await;
    archive_due(&t).await;
    // the one read is the new sheet's first row (is the header in?); the video's row is added at once
    assert_eq!(g.sheet_reads(), vec!["A1:F1".to_string()]);
    let w = finished(&t, &a, &p, "a dog", &bytes(3000, 146)).await;
    archive_due(&t).await;
    assert_eq!(g.sheet_reads(), vec!["A1:F1".to_string()], "a later video's first try read the sheet");
    assert_eq!(g.count(Kind::SheetUpdate), 0, "no row was written over");
    assert_eq!(g.count(Kind::SheetAppend), 3, "the header and one row per video");
    for x in [&v, &w] {
        assert!(archived(&t, x.id).await.generation);
        assert_eq!(index_rows(&g, "Spring Ads", x).len(), 1, "{}", x.short);
    }
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_lost_answer_to_an_index_row_adds_no_second_row() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;

    // the project's first video: the header goes in, then the video's row reaches the sheet but Google's answer is lost
    let first = finished(&t, &a, &p, "a cat", &bytes(3000, 140)).await;
    g.fail_after(Kind::SheetAppend, 1, Fault::StoredThenStatus(503), 1);
    archive_due(&t).await;
    let j = job(&t, first.id).await;
    assert_eq!((j.state, j.attempt, j.indexed), (0, 1, false), "the lost answer is tried again: {j:?}");
    assert_eq!(index_rows(&g, "Spring Ads", &first).len(), 1, "the row reached the sheet: {:?}", index_sheet(&g, "Spring Ads").rows);
    make_due(&t, first.id).await;
    archive_due(&t).await;
    assert_eq!(job(&t, first.id).await.state, 1);
    let mp4 = archived(&t, first.id).await.drive_id.unwrap();
    let want = vec![link(&mp4), "a cat".to_string(), "seedance-2.5".to_string(), "sara".to_string(), created_cell(&t, &first).await, first.short.clone()];
    assert_eq!(index_rows(&g, "Spring Ads", &first), vec![want], "one row for the video: {:?}", index_sheet(&g, "Spring Ads").rows);

    // later videos: the answer lost to a 503, then to a cut connection
    let mut videos = vec![first];
    for (n, fault) in [Fault::StoredThenStatus(503), Fault::StoredThenCut].into_iter().enumerate() {
        let v = finished(&t, &a, &p, "a dog", &bytes(3000, 141 + n as u8)).await;
        g.fail(Kind::SheetAppend, fault.clone(), 1);
        archive_due(&t).await;
        assert_eq!(job(&t, v.id).await.state, 0, "{fault:?}");
        assert_eq!(index_rows(&g, "Spring Ads", &v).len(), 1, "{fault:?}: the row reached the sheet");
        make_due(&t, v.id).await;
        archive_due(&t).await;
        assert_eq!(job(&t, v.id).await.state, 1, "{fault:?}");
        assert_eq!(index_rows(&g, "Spring Ads", &v).len(), 1, "{fault:?}: one row for the video: {:?}", index_sheet(&g, "Spring Ads").rows);
        videos.push(v);
    }
    // a row that never reached the sheet (a plain 503) is added by the next try: no video goes without its row
    let v = finished(&t, &a, &p, "a cow", &bytes(3000, 143)).await;
    g.fail(Kind::SheetAppend, Fault::Status(503), 1);
    archive_due(&t).await;
    assert!(index_rows(&g, "Spring Ads", &v).is_empty());
    make_due(&t, v.id).await;
    archive_due(&t).await;
    assert_eq!(index_rows(&g, "Spring Ads", &v).len(), 1, "{:?}", index_sheet(&g, "Spring Ads").rows);
    videos.push(v);

    // the header and one row per video, each linking its copy; every value written RAW
    let rows = index_sheet(&g, "Spring Ads").rows;
    assert_eq!(rows.len(), 1 + videos.len(), "{rows:?}");
    assert_eq!(rows[0], HEADER.map(String::from).to_vec());
    for v in &videos {
        let mp4 = archived(&t, v.id).await.drive_id.unwrap();
        assert_eq!(index_rows(&g, "Spring Ads", v)[0][0], link(&mp4), "{}", v.short);
    }
    assert!(g.appends().iter().all(|(_, option, _)| option.as_deref() == Some("RAW")), "{:?}", g.appends());
    assert!(g.updates().iter().all(|(_, option, _, _)| option.as_deref() == Some("RAW")), "{:?}", g.updates());
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn each_reference_is_copied_once_per_project_with_shortcuts_beside_each_video() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let q = t.project(&a, "Autumn").await;
    let picture = png(64, 64);
    let h = t.upload_ref(&a.token, &picture, "png").await;
    let refs = [("image", h.as_str(), "cat.png")];
    let v1 = finished_with(&t, &a, &p, "like @Image1, running", &refs, &bytes(3000, 11)).await;
    let v2 = finished_with(&t, &a, &p, "like @Image1, sleeping", &refs, &bytes(3000, 12)).await;
    let v3 = finished_with(&t, &a, &q, "like @Image1, in autumn", &refs, &bytes(3000, 13)).await;
    assert_eq!(archive_due(&t).await, 3);

    let copy_name = format!("{}_cat.png", &h[..12]);
    for (project, videos) in [("Spring Ads", vec![&v1, &v2]), ("Autumn", vec![&v3])] {
        let dir = g.at(&["Tavio Generator Archive", project, "_references"]);
        let copies = g.children(&dir.id);
        assert_eq!(copies.len(), 1, "{project}: one copy of the reference");
        assert_eq!(copies[0].name, copy_name);
        assert!(copies[0].bytes == picture, "{project}: the copy is the file");
        assert_eq!(copies[0].md5.as_deref(), Some(md5_hex(&picture).as_str()));
        for v in videos {
            let shortcuts = g.child(&video_folder(&g, project, v).id, "references");
            let inside = g.children(&shortcuts.id);
            assert_eq!(inside.len(), 1, "{project}/{}", v.short);
            assert_eq!((inside[0].name.as_str(), inside[0].mime.as_str()), ("image1_cat.png", SHORTCUT));
            assert_eq!(inside[0].shortcut_target.as_deref(), Some(copies[0].id.as_str()));
            // the record links the project's copy
            let record: Value = serde_json::from_slice(&g.child(&video_folder(&g, project, v).id, &format!("{}.json", v.short)).bytes).unwrap();
            assert_eq!(record["references"][0]["link"], link(&copies[0].id).as_str());
            assert_eq!(record["references"][0]["label"], "@Image1");
            assert_eq!(record["references"][0]["name"], "cat.png");
        }
    }
    // uploaded twice in all: once per project
    assert_eq!(g.count_named(Kind::UploadMultipart, &copy_name), 2);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn an_upload_cut_in_the_middle_of_a_piece_goes_on_from_where_drive_stands() {
    // 512 KiB pieces: a cut can leave Drive holding half a piece
    let (t, g) = connected_app(|c| c.drive_piece_bytes = 512 * 1024).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(1_300_000, 14)).await;
    // the second piece is cut after 300 KiB reached Drive, which keeps one whole 256 KiB unit of it
    g.fail_later(Kind::UploadPiece, &v.mp4(), 1, Fault::Cut { after: 300 * 1024 }, 1);
    assert_eq!(archive_due(&t).await, 1);
    let arch = archived(&t, v.id).await;
    assert!(arch.generation, "{:?} {:?}", arch, job(&t, v.id).await);
    let folder = video_folder(&g, "Spring Ads", &v);
    let mp4 = g.child(&folder.id, &v.mp4());
    assert!(mp4.bytes == v.bytes, "the resumed upload holds every byte once");
    // pieces: 0-512K, 512K-1M (cut), then from 768K (where Drive stood, learned by asking) to the end
    let pieces: Vec<(Option<usize>, u16)> = g.calls().iter().filter(|c| c.kind == Kind::UploadPiece).map(|c| (c.start, c.status)).collect();
    assert_eq!(pieces, vec![(Some(0), 308), (Some(512 * 1024), 0), (Some(768 * 1024), 200)]);
    assert_eq!(g.count(Kind::UploadStatus), 1, "it asked Drive where it stood once");
    assert_eq!((g.range_mismatches(), g.bad_pieces()), (0, 0), "every piece started exactly where Drive stood");
    assert_eq!(g.count(Kind::UploadStart), 1, "the same session went on");
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt), (1, 0), "a piece cut and resumed costs the job no try");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_cut_off_try_leaves_no_second_copy() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;

    // Drive keeps the upload but its answer is lost (a 503, then a cut connection): the next try finds it by name and
    // MD5 and uses it
    for (n, fault) in [Fault::StoredThenStatus(503), Fault::StoredThenCut].into_iter().enumerate() {
        let v = finished(&t, &a, &p, "a cat", &bytes(9000, 20 + n as u8)).await;
        g.fail_named(Kind::UploadMultipart, &v.mp4(), fault.clone(), 1);
        archive_due(&t).await;
        assert!(!archived(&t, v.id).await.generation, "{fault:?}: not archived before Drive's copy was checked");
        let j = job(&t, v.id).await;
        assert_eq!((j.state, j.attempt), (0, 1), "{fault:?}: {j:?}");
        let folder = video_folder(&g, "Spring Ads", &v);
        assert_eq!(g.named(&folder.id, &v.mp4()).len(), 1, "{fault:?}: Drive holds the copy");
        make_due(&t, v.id).await;
        archive_due(&t).await;
        let copies = g.named(&folder.id, &v.mp4());
        assert_eq!(copies.len(), 1, "{fault:?}: no second copy");
        assert_eq!(g.count_named(Kind::UploadMultipart, &v.mp4()), 1, "{fault:?}: sent once");
        let arch = archived(&t, v.id).await;
        assert!(arch.generation, "{fault:?}");
        assert_eq!(arch.drive_id.as_deref(), Some(copies[0].id.as_str()));
    }

    // a copy of the same name whose MD5 differs (a broken earlier copy) is not taken: the video goes up again
    let v = finished(&t, &a, &p, "a dog", &bytes(9000, 30)).await;
    g.fail_named(Kind::UploadMultipart, &v.mp4(), Fault::Status(503), 1);
    archive_due(&t).await;
    let folder = video_folder(&g, "Spring Ads", &v);
    let broken = g.put_file(&folder.id, &v.mp4(), "video/mp4", &bytes(9000, 31));
    make_due(&t, v.id).await;
    archive_due(&t).await;
    let arch = archived(&t, v.id).await;
    assert!(arch.generation);
    assert_ne!(arch.drive_id.as_deref(), Some(broken.as_str()));
    assert_eq!(g.file(arch.drive_id.as_deref().unwrap()).unwrap().bytes, v.bytes);
    assert_eq!(g.named(&folder.id, &v.mp4()).len(), 2, "the broken copy stays: nothing in Drive is deleted");

    // a resumable session left unfinished makes no file: the next try starts a new one
    let big = finished(&t, &a, &p, "a horse", &bytes(600_000, 32)).await;
    g.fail_named(Kind::UploadPiece, &big.mp4(), Fault::Status(400), 1);
    archive_due(&t).await;
    let folder = video_folder(&g, "Spring Ads", &big);
    assert!(g.named(&folder.id, &big.mp4()).is_empty());
    make_due(&t, big.id).await;
    archive_due(&t).await;
    assert_eq!(g.named(&folder.id, &big.mp4()).len(), 1);
    assert!(archived(&t, big.id).await.generation);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn an_md5_mismatch_leaves_the_video_unarchived_and_the_job_retries() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let small = finished(&t, &a, &p, "a cat", &bytes(9000, 40)).await;
    let big = finished(&t, &a, &p, "a dog", &bytes(600_000, 41)).await;
    g.fail_named(Kind::UploadMultipart, &small.mp4(), Fault::WrongMd5, 1);
    g.fail_named(Kind::UploadPiece, &big.mp4(), Fault::WrongMd5, 1);
    let before = cursor(&t).await;
    archive_due(&t).await;
    for v in [&small, &big] {
        let arch = archived(&t, v.id).await;
        assert!(!arch.generation && !arch.output && arch.drive_id.is_none() && arch.drive_md5.is_none(), "{}: {arch:?}", v.short);
        let j = job(&t, v.id).await;
        assert_eq!((j.state, j.attempt, j.video_id.as_deref()), (0, 1, None), "{}: {j:?}", v.short);
        assert!((25.0..=31.0).contains(&j.wait_s), "{}: the first retry waits 30 s: {j:?}", v.short);
        assert!(j.last_error.as_deref().unwrap_or("").contains("checksum"), "{j:?}");
        // the prompt, record and index row wait for a verified video
        assert!(j.prompt_id.is_none() && j.json_id.is_none() && !j.indexed, "{j:?}");
    }
    // the app was told nothing
    assert!(changes(&t, &a, before).await["generations"].as_array().unwrap().is_empty());
    for v in [&small, &big] {
        make_due(&t, v.id).await;
    }
    archive_due(&t).await;
    for v in [&small, &big] {
        let arch = archived(&t, v.id).await;
        assert!(arch.generation, "{}", v.short);
        let f = g.file(arch.drive_id.as_deref().unwrap()).unwrap();
        assert!(f.bytes == v.bytes && f.md5.as_deref() == Some(md5_hex(&v.bytes).as_str()));
        // the damaged copy stays in Drive beside the good one
        assert_eq!(g.named(&video_folder(&g, "Spring Ads", v).id, &v.mp4()).len(), 2);
    }
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_damaged_small_file_is_sent_again_not_kept() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat on a wall", &bytes(3000, 45)).await;
    g.fail_named(Kind::UploadMultipart, "_prompt.txt", Fault::WrongMd5, 1);
    g.fail_named(Kind::UploadMultipart, ".json", Fault::WrongMd5, 1);
    archive_due(&t).await;
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt, j.prompt_id.as_deref()), (0, 1, None), "{j:?}");
    assert!(j.last_error.as_deref().unwrap_or("").contains("checksum"), "{j:?}");
    assert!(archived(&t, v.id).await.generation, "the video itself was verified");
    // the record's upload is damaged on the next try
    make_due(&t, v.id).await;
    archive_due(&t).await;
    make_due(&t, v.id).await;
    archive_due(&t).await;
    let j = job(&t, v.id).await;
    assert_eq!(j.state, 1, "{j:?}");
    // the files the job settled on are the good copies; the damaged ones stay beside them (nothing is deleted)
    let prompt = g.file(j.prompt_id.as_deref().unwrap()).unwrap();
    assert_eq!(prompt.md5.as_deref(), Some(md5_hex(v.prompt.as_bytes()).as_str()), "the job kept a damaged prompt file");
    let record = g.file(j.json_id.as_deref().unwrap()).unwrap();
    assert_eq!(record.md5.as_deref(), Some(md5_hex(&record.bytes).as_str()), "the job kept a damaged record");
    let folder = video_folder(&g, "Spring Ads", &v);
    assert_eq!(g.named(&folder.id, &format!("{}_prompt.txt", v.short)).len(), 2);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_file_never_goes_to_an_upload_address_off_the_api_host() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(600_000, 46)).await;
    g.fail_named(Kind::UploadStart, &v.mp4(), Fault::ForeignSession, 1);
    archive_due(&t).await;
    assert_eq!(g.count(Kind::UploadPiece) + g.count(Kind::UploadStatus), 0, "bytes went to an upload address on another host");
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt), (0, 1), "{j:?}");
    assert!(j.last_error.as_deref().unwrap_or("").contains("upload address is not on the API's host"), "{j:?}");
    make_due(&t, v.id).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_network_failure_never_shows_the_upload_address() {
    let logs = Logs::capture();
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(600_000, 47)).await;
    // a piece is cut, and so is the question where Drive stands
    g.fail_named(Kind::UploadPiece, &v.mp4(), Fault::Cut { after: 64 * 1024 }, 1);
    g.fail(Kind::UploadStatus, Fault::Cut { after: 0 }, 1);
    archive_due(&t).await;
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt), (0, 1), "{j:?}");
    let words = j.last_error.clone().unwrap_or_default();
    assert!(words.starts_with("Google is busy or not reached"), "{words}");
    let session = g.calls().iter().find(|c| c.kind == Kind::UploadPiece).and_then(|c| c.query.get("upload_id").cloned()).expect("a session");
    for bad in [session.as_str(), "upload_id", "/upload/", g.base.as_str()] {
        assert!(!words.contains(bad), "the job's last problem shows {bad}: {words}");
    }
    assert!(!logs.text().contains(&session), "the upload address is in the logs");
    // the next try starts a new session and goes through
    make_due(&t, v.id).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn two_projects_of_one_name_archived_at_once_never_share_a_folder() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let pa = t.project(&a, "Ads").await;
    let pb = t.project(&b, "Ads").await;
    let va = finished(&t, &a, &pa, "a cat", &bytes(2000, 48)).await;
    let vb = finished(&t, &b, &pb, "a dog", &bytes(2000, 49)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    g.slow(Kind::List, Duration::from_millis(60));
    g.slow(Kind::Create, Duration::from_millis(60));
    let d = archive(&t);
    let _ = tokio::join!(drive::archive::work_next(&t.state, &d), drive::archive::work_next(&t.state, &d));
    for v in [&va, &vb] {
        if !archived(&t, v.id).await.generation {
            make_due(&t, v.id).await;
        }
    }
    archive_due(&t).await;
    assert!(archived(&t, va.id).await.generation && archived(&t, vb.id).await.generation);
    let root = g.archive_root();
    let (ads, ads2) = (g.child(&root.id, "Ads"), g.child(&root.id, "Ads (2)"));
    let names: Vec<(String, String)> = sqlx::query_as("SELECT project_id::text, folder_id FROM drive_projects ORDER BY folder_name").fetch_all(&t.db).await.unwrap();
    assert_eq!(names.len(), 2);
    assert_ne!(names[0].1, names[1].1, "two projects share one folder");
    // each video sits in its own project's folder
    for (v, project) in [(&va, &pa), (&vb, &pb)] {
        let folder = names.iter().find(|(p, _)| p == project).unwrap().1.clone();
        let inside = if folder == ads.id { "Ads" } else { assert_eq!(folder, ads2.id); "Ads (2)" };
        video_folder(&g, inside, v);
    }
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn two_projects_whose_names_differ_only_in_case_archived_at_once_get_two_names() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let pa = t.project(&a, "Ads").await;
    let pb = t.project(&b, "ads").await;
    let va = finished(&t, &a, &pa, "a cat", &bytes(2000, 150)).await;
    let vb = finished(&t, &b, &pb, "a dog", &bytes(2000, 151)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    // slow answers keep both workers inside the naming step at the same time
    g.slow(Kind::List, Duration::from_millis(60));
    g.slow(Kind::Create, Duration::from_millis(60));
    let d = archive(&t);
    let (one, two) = tokio::join!(drive::archive::work_next(&t.state, &d), drive::archive::work_next(&t.state, &d));
    assert!(one && two, "each worker took a job");
    assert!(archived(&t, va.id).await.generation && archived(&t, vb.id).await.generation, "both went through on their first try");

    // a PC syncing the archive cannot keep "Ads" and "ads" side by side: the two folders differ whatever the case
    let mut names: Vec<String> = g.children(&g.archive_root().id).into_iter().filter(|f| f.mime == FOLDER).map(|f| f.name).collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_ne!(names[0].to_lowercase(), names[1].to_lowercase(), "two project folders differ only in case: {names:?}");
    // both are recorded, each with its own folder: one project took its own name, the other the name with " (2)"
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT project_id::text, folder_name, folder_id FROM drive_projects ORDER BY folder_name").fetch_all(&t.db).await.unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let of = |p: &str| rows.iter().find(|r| r.0 == p).cloned().expect("the project's folder is recorded");
    let (ra, rb) = (of(&pa), of(&pb));
    let fits = |got: &str, own: &str| got == own || got == format!("{own} (2)");
    assert!(fits(&ra.1, "Ads") && fits(&rb.1, "ads"), "{rows:?}");
    assert_eq!(usize::from(ra.1.ends_with(" (2)")) + usize::from(rb.1.ends_with(" (2)")), 1, "{rows:?}");
    assert_ne!(ra.2, rb.2, "two projects share one folder");
    // each video sits in its own project's folder
    video_folder(&g, &ra.1, &va);
    video_folder(&g, &rb.1, &vb);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn two_workers_on_one_project_make_one_folder_one_copy_and_one_sheet() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let h = t.upload_ref(&a.token, &png(48, 48), "png").await;
    let refs = [("image", h.as_str(), "cat.png")];
    let v1 = finished_with(&t, &a, &p, "like @Image1, one", &refs, &bytes(3000, 50)).await;
    let v2 = finished_with(&t, &a, &p, "like @Image1, two", &refs, &bytes(3000, 51)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    // slow answers keep both workers inside the same steps at the same time
    for kind in [Kind::List, Kind::Create, Kind::UploadMultipart, Kind::SheetRead] {
        g.slow(kind, Duration::from_millis(60));
    }
    let d = archive(&t);
    let (one, two) = tokio::join!(drive::archive::work_next(&t.state, &d), drive::archive::work_next(&t.state, &d));
    assert!(one && two, "each worker took a job");
    assert!(archived(&t, v1.id).await.generation && archived(&t, v2.id).await.generation);

    let root = g.archive_root();
    assert_eq!(g.named(&root.id, "Spring Ads").len(), 1, "one project folder");
    let project = g.child(&root.id, "Spring Ads");
    assert_eq!(g.named(&project.id, "_references").len(), 1);
    assert_eq!(g.children(&g.child(&project.id, "_references").id).len(), 1, "one copy of the reference");
    assert_eq!(g.named(&project.id, "_index").len(), 1, "one index sheet");
    let sheet = g.child(&project.id, "_index");
    assert_eq!(sheet.rows.len(), 3, "one header and one row per video: {:?}", sheet.rows);
    assert_eq!(sheet.rows[0], HEADER.map(String::from).to_vec());
    let months: Vec<File> = g.children(&project.id).into_iter().filter(|f| f.mime == FOLDER && f.name.len() == 7).collect();
    assert_eq!(months.len(), 1, "one month folder");
    assert_eq!(g.children(&months[0].id).len(), 1, "one day folder");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM drive_projects").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 1);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn project_folder_names_are_cleaned_unique_and_kept_after_a_rename() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    // cleaned and Windows-safe; the quote stays and must survive Drive's search
    let messy = t.project(&a, "  Sara's \"Spring\": Ads/2026 <v2>?*|  .").await;
    let v = finished(&t, &a, &messy, "a cat", &bytes(2000, 60)).await;
    archive_due(&t).await;
    let root = g.archive_root();
    let clean = g.child(&root.id, "Sara's Spring Ads 2026 v2");
    let w = finished(&t, &a, &messy, "a dog", &bytes(2000, 61)).await;
    archive_due(&t).await;
    assert_eq!(g.named(&root.id, "Sara's Spring Ads 2026 v2").len(), 1, "found again, not made twice");
    assert!(archived(&t, v.id).await.generation && archived(&t, w.id).await.generation);
    assert!(!g.children(&clean.id).is_empty());

    // a name another project's folder already has gets " (2)", then " (3)" (three editors, each with an "Ads")
    let c = t.editor("cy").await;
    let ads_a = t.project(&a, "Ads").await;
    let ads_b = t.project(&b, "Ads").await;
    let ads_c = t.project(&c, "Ads").await;
    for (who, project, seed) in [(&a, &ads_a, 62u8), (&b, &ads_b, 63), (&c, &ads_c, 64)] {
        finished(&t, who, project, "a cow", &bytes(2000, seed)).await;
        archive_due(&t).await;
    }
    // taken is taken whatever the case: Windows cannot keep "Ads" and "ads" side by side
    let d = t.editor("dee").await;
    let ads_d = t.project(&d, "ads").await;
    finished(&t, &d, &ads_d, "a cow", &bytes(2000, 65)).await;
    archive_due(&t).await;
    for name in ["Ads", "Ads (2)", "Ads (3)", "ads (4)"] {
        assert_eq!(g.named(&root.id, name).len(), 1, "{name}");
    }
    let names: Vec<(String, String)> = sqlx::query_as("SELECT project_id::text, folder_name FROM drive_projects").fetch_all(&t.db).await.unwrap();
    for (project, want) in [(&ads_a, "Ads"), (&ads_b, "Ads (2)"), (&ads_c, "Ads (3)"), (&ads_d, "ads (4)")] {
        assert!(names.contains(&(project.to_string(), want.to_string())), "{project} -> {want}: {names:?}");
    }
    let mut lower: Vec<String> = names.iter().map(|(_, n)| n.to_lowercase()).collect();
    lower.sort();
    lower.dedup();
    assert_eq!(lower.len(), names.len(), "two project folders differ only in case: {names:?}");

    // nothing left after cleaning: "Project"
    let empty = t.project(&a, "???").await;
    finished(&t, &a, &empty, "a pig", &bytes(2000, 66)).await;
    archive_due(&t).await;
    g.child(&root.id, "Project");
    // a name Windows keeps for a device is never a folder name
    for (n, name) in ["CON", "nul", "Com1", "LPT9.final", "aux "].iter().enumerate() {
        let project = t.project(&b, name).await;
        let v = finished(&t, &b, &project, "a hen", &bytes(2000, 70 + n as u8)).await;
        archive_due(&t).await;
        let folder: String = sqlx::query_scalar("SELECT folder_name FROM drive_projects WHERE project_id = $1::uuid").bind(&project).fetch_one(&t.db).await.unwrap();
        assert!(windows_keeps(&folder), "{name:?} became the folder {folder:?}, which Windows cannot keep");
        assert!(folder.to_lowercase().contains(name.trim().split('.').next().unwrap().to_lowercase().as_str()), "{folder:?} still shows {name:?}");
        assert!(archived(&t, v.id).await.generation);
    }

    // renaming the project in the app renames nothing in Drive: the next video goes into the same folder
    let (s, body) = t.patch(Some(&a.token), &format!("/v1/projects/{ads_a}"), json!({"name": "Brand New"})).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let x = finished(&t, &a, &ads_a, "a duck", &bytes(2000, 68)).await;
    archive_due(&t).await;
    assert!(g.named(&root.id, "Brand New").is_empty());
    let folder = video_folder(&g, "Ads", &x);
    assert!(!g.named(&folder.id, &x.mp4()).is_empty());
    assert_eq!(g.count(Kind::Update), 0, "no Drive file was renamed");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_daily_byte_counter_warns_once_per_utc_day() {
    let logs = Logs::capture();
    // a team calendar whose date differs from UTC's right now: the counter still goes by the UTC day
    let utc_hour = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 3600 % 24;
    let zone = if utc_hour >= 10 { "Pacific/Kiritimati" } else { "Pacific/Pago_Pago" };
    let (t, g) = connected_app(|c| {
        c.drive_warn_gb = 1;
        c.budget_tz = zone.to_string();
    })
    .await;
    let (utc_day, team_day): (String, String) =
        sqlx::query_as("SELECT ((now() AT TIME ZONE 'UTC')::date)::text, ((now() AT TIME ZONE $1)::date)::text").bind(zone).fetch_one(&t.db).await.unwrap();
    assert_ne!(utc_day, team_day, "the test needs a calendar on another date than UTC's");
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    // yesterday was warned already; today stands 5000 bytes below the warning
    sqlx::query(
        "INSERT INTO drive_daily_bytes (day, bytes, warned_at) VALUES ((now() AT TIME ZONE 'UTC')::date - 1, 1000000500, now() - interval '1 day'),
                ((now() AT TIME ZONE 'UTC')::date, 999995000, NULL)",
    )
    .execute(&t.db)
    .await
    .unwrap();
    let small = finished(&t, &a, &p, "a cat", &bytes(1000, 70)).await;
    archive_due(&t).await;
    assert!(archived(&t, small.id).await.generation);
    // the video, its prompt file and its record were not enough to reach 1 GB... unless they were
    let (total, warned, _) = today_bytes(&t).await.unwrap();
    assert_eq!(warned, total >= 1_000_000_000);
    let v = finished(&t, &a, &p, "a dog", &bytes(6000, 71)).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation, "uploading goes on past the warning");
    let (total, warned, refused) = today_bytes(&t).await.unwrap();
    assert!(total >= 1_000_000_000 && warned && !refused, "{total} {warned} {refused}");
    let rows = audits(&t, "drive_daily_warning").await;
    assert_eq!(rows.len(), 1, "one warning for today: {rows:?}");
    let today: String = sqlx::query_scalar("SELECT ((now() AT TIME ZONE 'UTC')::date)::text").fetch_one(&t.db).await.unwrap();
    assert_eq!(rows[0].1, today);
    assert_eq!(rows[0].2["warn_gb"], 1);
    assert!(rows[0].2["bytes"].as_i64().unwrap() >= 1_000_000_000);
    // more uploads the same day write no second warning
    let w = finished(&t, &a, &p, "a cow", &bytes(6000, 72)).await;
    archive_due(&t).await;
    assert!(archived(&t, w.id).await.generation);
    assert_eq!(audits(&t, "drive_daily_warning").await.len(), 1);
    // the day counted is UTC's, not the team calendar's, and the log says so once
    assert_eq!(rows[0].1, utc_day);
    let days: Vec<(String, i64)> = sqlx::query_as("SELECT day::text, bytes FROM drive_daily_bytes ORDER BY day").fetch_all(&t.db).await.unwrap();
    assert_eq!(days.len(), 2, "only yesterday's and today's UTC rows: {days:?} (team day {team_day})");
    assert_eq!(days[0].1, 1_000_000_500, "yesterday's (UTC) count is untouched: {days:?}");
    assert_eq!(days[1].0, utc_day);
    let text = logs.text();
    let warnings = text.matches(&format!("GB sent today (UTC {utc_day})")).count();
    assert_eq!(warnings, 1, "one warning line in the log");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn after_the_warning_a_rate_refusal_of_an_upload_pauses_until_0005_utc() {
    let (t, g) = connected_app(|c| c.drive_warn_gb = 1).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;

    // before the warning a rate refusal is only busy: the job waits its backoff, nothing pauses
    let early = finished(&t, &a, &p, "a cat", &bytes(2000, 80)).await;
    g.fail_named(Kind::UploadMultipart, &early.mp4(), Fault::Reason(403, "rateLimitExceeded"), 1);
    archive_due(&t).await;
    let j = job(&t, early.id).await;
    assert_eq!((j.state, j.attempt), (0, 1), "{j:?}");
    assert_eq!(pause_of(&t).await.0, None, "no pause before the warning");
    assert!(audits(&t, "drive_daily_limit").await.is_empty());

    // past the warning, the same refusal of an upload is Google's daily limit
    sqlx::query("INSERT INTO drive_daily_bytes (day, bytes) VALUES ((now() AT TIME ZONE 'UTC')::date, 1000000001) ON CONFLICT (day) DO UPDATE SET bytes = 1000000001")
        .execute(&t.db)
        .await
        .unwrap();
    let v = finished(&t, &a, &p, "a dog", &bytes(2000, 81)).await;
    g.fail_named(Kind::UploadMultipart, &v.mp4(), Fault::Reason(403, "rateLimitExceeded"), 1);
    drive::archive::enqueue(&t.db).await.unwrap();
    // the early job is not due; only v's runs
    assert!(turn(&t).await);
    let want = until_0005_utc(&t).await;
    let (paused, last) = pause_of(&t).await;
    let paused = paused.expect("the uploads are paused");
    assert!((paused - want).abs() < 5.0, "paused for {paused} s, until 00:05 UTC is {want} s");
    assert_eq!(last.as_deref(), Some("Google's daily upload limit was reached; uploads go on after midnight UTC."));
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt), (0, 0), "the job waits without spending a try: {j:?}");
    assert!((j.wait_s - want).abs() < 5.0, "{j:?} {want}");
    let rows = audits(&t, "drive_daily_limit").await;
    assert_eq!(rows.len(), 1);
    assert!(today_bytes(&t).await.unwrap().2, "the day's refusal is noted");
    // nothing is claimed while paused, even a job that is due
    make_due(&t, v.id).await;
    make_due(&t, early.id).await;
    assert!(!turn(&t).await, "a job was worked during the pause");
    assert!(!archived(&t, v.id).await.generation);

    // the reasons dailyLimitExceeded and uploadLimitExceeded pause the same way; still one audit row per UTC day
    for reason in ["dailyLimitExceeded", "uploadLimitExceeded"] {
        sqlx::query("UPDATE drive_accounts SET paused_until = NULL, last_error = NULL").execute(&t.db).await.unwrap();
        make_due(&t, v.id).await;
        make_due(&t, early.id).await;
        g.fail(Kind::UploadMultipart, Fault::Reason(403, reason), 1);
        assert!(turn(&t).await);
        let (paused, _) = pause_of(&t).await;
        assert!((paused.expect("paused") - until_0005_utc(&t).await).abs() < 5.0, "{reason}");
        assert_eq!(audits(&t, "drive_daily_limit").await.len(), 1, "{reason}: no second row the same day");
    }
    // a rate refusal of something that is not an upload is only busy, even past the warning
    sqlx::query("UPDATE drive_accounts SET paused_until = NULL, last_error = NULL").execute(&t.db).await.unwrap();
    let c = finished(&t, &a, &p, "a pig", &bytes(2000, 82)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    sqlx::query("UPDATE archive_jobs SET run_after = now() + interval '1 hour' WHERE generation_id <> $1").bind(c.id).execute(&t.db).await.unwrap();
    g.fail(Kind::List, Fault::Reason(403, "rateLimitExceeded"), 1);
    assert!(turn(&t).await);
    assert_eq!(pause_of(&t).await.0, None, "a refused search does not pause the uploads");
    assert_eq!(job(&t, c.id).await.attempt, 1);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_daily_limit_reason_pauses_even_before_the_warning() {
    for reason in ["dailyLimitExceeded", "uploadLimitExceeded"] {
        let (t, g) = connected_app(|_| {}).await;
        let a = t.editor("sara").await;
        let p = t.project(&a, "Spring Ads").await;
        let v = finished(&t, &a, &p, "a cat", &bytes(2000, 90)).await;
        g.fail_named(Kind::UploadMultipart, &v.mp4(), Fault::Reason(403, reason), 1);
        archive_due(&t).await;
        let (paused, last) = pause_of(&t).await;
        assert!((paused.expect("paused") - until_0005_utc(&t).await).abs() < 5.0, "{reason}");
        assert!(last.unwrap().contains("daily upload limit"), "{reason}");
        assert_eq!(audits(&t, "drive_daily_limit").await.len(), 1, "{reason}");
        let j = job(&t, v.id).await;
        assert_eq!((j.state, j.attempt), (0, 0), "{reason}: {j:?}");
        g.assert_nothing_deleted();
    }
}

#[tokio::test]
async fn a_job_gives_up_only_when_trying_again_cannot_help() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;

    // the server no longer has the original
    let gone = finished(&t, &a, &p, "a cat", &bytes(2000, 100)).await;
    std::fs::remove_file(takes_server::worker::original_path(t.media.path(), gone.id)).unwrap();
    // the video is not finished (any more)
    let unfinished = finished(&t, &a, &p, "a dog", &bytes(2000, 101)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    sqlx::query("UPDATE generations SET state = 3 WHERE id = $1").bind(unfinished.id).execute(&t.db).await.unwrap();
    archive_due(&t).await;
    let j = job(&t, gone.id).await;
    assert_eq!((j.state, j.last_error.as_deref()), (2, Some("the original is not on the server")));
    let j = job(&t, unfinished.id).await;
    assert_eq!((j.state, j.last_error.as_deref()), (2, Some("the video is not finished")));
    assert_eq!(g.count_named(Kind::UploadMultipart, &gone.mp4()), 0);
    // a given-up job is not tried again and shows in the status line
    assert_eq!(archive_due(&t).await, 0);
    assert!(drive::status(&t.db, &t.state.cfg).await.unwrap().contains(" 2 given up;"));

    // the account changed after the video's own copy was verified: its other parts belong to the old account
    let half = finished(&t, &a, &p, "a cow", &bytes(2000, 102)).await;
    g.fail(Kind::SheetAppend, Fault::Status(503), 10);
    archive_due(&t).await;
    assert!(archived(&t, half.id).await.generation);
    assert_eq!(job(&t, half.id).await.state, 0);
    // the account changed before anything was verified: the job starts over in the new account
    let fresh = finished(&t, &a, &p, "a pig", &bytes(2000, 103)).await;
    g.fail_named(Kind::UploadMultipart, &fresh.mp4(), Fault::Status(503), 1);
    archive_due(&t).await;
    let old = job(&t, fresh.id).await;
    assert!(old.folder_id.is_some() && old.account_id.is_some());
    connect(&t, None).await.unwrap();
    let new_account: uuid::Uuid = sqlx::query_scalar("SELECT id FROM drive_accounts WHERE enabled").fetch_one(&t.db).await.unwrap();
    assert_ne!(Some(new_account), old.account_id);
    g.clear_faults();
    make_due(&t, half.id).await;
    make_due(&t, fresh.id).await;
    archive_due(&t).await;
    let j = job(&t, half.id).await;
    assert_eq!((j.state, j.last_error.as_deref()), (2, Some("the Drive account changed before this video's archive was complete")));
    let j = job(&t, fresh.id).await;
    assert_eq!((j.state, j.account_id), (1, Some(new_account)), "{j:?}");
    assert!(archived(&t, fresh.id).await.generation);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn every_other_failure_retries_with_waits_from_30_s_doubling_to_an_hour() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(2000, 110)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    // Google busy (5xx) at the first search, nine times running
    g.fail(Kind::List, Fault::Status(503), 9);
    let mut waits = Vec::new();
    for _ in 0..9 {
        make_due(&t, v.id).await;
        assert!(turn(&t).await);
        let j = job(&t, v.id).await;
        assert_eq!(j.state, 0, "{j:?}");
        waits.push(j.wait_s.round() as i64);
    }
    let want = [30, 60, 120, 240, 480, 960, 1920, 3600, 3600];
    for (got, want) in waits.iter().zip(want) {
        assert!((got - want).abs() <= 2, "waits {waits:?}, want {want:?}");
    }
    assert_eq!(job(&t, v.id).await.attempt, 9);
    let row = t.row(&v.id.to_string()).await;
    assert_eq!((row["state"].as_i64(), row["archived_at"].is_null()), (Some(2), true), "the generation is never touched");
    // other refusals retry too: a 400, then it goes through and the tries start over
    g.fail(Kind::List, Fault::Status(400), 1);
    make_due(&t, v.id).await;
    assert!(turn(&t).await);
    assert_eq!(job(&t, v.id).await.attempt, 10);
    // Google's Retry-After counts when it is longer than the backoff, up to an hour
    for (after, want) in [(5000u64, 3600i64), (7, 3600)] {
        g.fail(Kind::List, Fault::RetryAfter(after), 1);
        make_due(&t, v.id).await;
        assert!(turn(&t).await);
        let j = job(&t, v.id).await;
        assert!((j.wait_s.round() as i64 - want).abs() <= 2, "Retry-After {after}: {j:?}");
    }
    make_due(&t, v.id).await;
    archive_due(&t).await;
    let j = job(&t, v.id).await;
    assert_eq!((j.state, j.attempt, j.last_error.as_deref()), (1, 0, None));
    // on a first try, a Retry-After longer than 30 s is the wait
    let w = finished(&t, &a, &p, "a dog", &bytes(2000, 111)).await;
    drive::archive::enqueue(&t.db).await.unwrap();
    g.fail(Kind::List, Fault::RetryAfter(100), 1);
    assert!(turn(&t).await);
    let j = job(&t, w.id).await;
    assert_eq!(j.attempt, 1);
    assert!((j.wait_s.round() as i64 - 100).abs() <= 2, "{j:?}");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_long_prompt_is_cut_only_in_the_description() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let prompt: String = (0..5000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let v = finished(&t, &a, &p, &prompt, &bytes(2000, 115)).await;
    archive_due(&t).await;
    let folder = video_folder(&g, "Spring Ads", &v);
    let mp4 = g.child(&folder.id, &v.mp4());
    assert_eq!(mp4.description.as_deref(), Some(&prompt[..4000]), "Drive's description holds the first 4000 characters");
    assert_eq!(mp4.search_text.as_deref(), Some(prompt.as_str()), "the search text holds all of it");
    assert_eq!(g.child(&folder.id, &format!("{}_prompt.txt", v.short)).bytes, prompt.as_bytes());
    assert_eq!(g.child(&g.child(&g.archive_root().id, "Spring Ads").id, "_index").rows[1][1], prompt);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_reference_the_server_no_longer_has_is_left_out() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let h = t.upload_ref(&a.token, &png(36, 36), "png").await;
    let v = finished_with(&t, &a, &p, "like @Image1", &[("image", h.as_str(), "cat.png")], &bytes(2000, 116)).await;
    let path = t.state.store.ref_path(takes_core::types::Hash128::from_hex(&h).unwrap(), "png");
    std::fs::remove_file(&path).unwrap();
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation, "the video is archived without it");
    assert_eq!(job(&t, v.id).await.state, 1);
    let folder = video_folder(&g, "Spring Ads", &v);
    assert!(g.children(&g.child(&folder.id, "references").id).is_empty(), "no shortcut to a copy that does not exist");
    let record: Value = serde_json::from_slice(&g.child(&folder.id, &format!("{}.json", v.short)).bytes).unwrap();
    assert_eq!(record["references"][0]["name"], "cat.png");
    assert!(record["references"][0]["link"].is_null(), "{record}");
    g.assert_nothing_deleted();
}

/// An open `GET /v1/stream`: true when a `change` event arrives within `within`.
async fn change_event(res: &mut reqwest::Response, buf: &mut String, within: Duration) -> bool {
    let end = tokio::time::Instant::now() + within;
    loop {
        while let Some(i) = buf.find("\n\n") {
            let block: String = buf.drain(..i + 2).collect();
            if block.contains("event: change") {
                return true;
            }
        }
        match tokio::time::timeout_at(end, res.chunk()).await {
            Ok(Ok(Some(c))) => buf.push_str(&String::from_utf8_lossy(&c).replace("\r\n", "\n")),
            _ => return false,
        }
    }
}

#[tokio::test]
async fn archiving_wakes_only_the_owners_stream() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(2000, 117)).await;
    let open = |u: &TestUser| t.http.get(format!("{}/v1/stream", t.base)).header("authorization", format!("Bearer {}", u.token)).send();
    let (mut sa, mut sb) = (open(&a).await.unwrap(), open(&b).await.unwrap());
    let (mut ba, mut bb) = (String::new(), String::new());
    // each stream starts with one event, then waits
    assert!(change_event(&mut sa, &mut ba, Duration::from_secs(10)).await);
    assert!(change_event(&mut sb, &mut bb, Duration::from_secs(10)).await);
    assert!(!change_event(&mut sa, &mut ba, Duration::from_millis(300)).await);
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    assert!(change_event(&mut sa, &mut ba, Duration::from_secs(10)).await, "the owner's app hears of the archive at once");
    assert!(!change_event(&mut sb, &mut bb, Duration::from_millis(500)).await, "nobody else does");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_refused_token_a_refused_sign_in_and_a_full_drive() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(2000, 120)).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);

    // the kept access token ran out early: one try is spent, the next one gets a new token and goes through
    g.expire_access_tokens();
    let refreshes = g.count(Kind::RefreshToken);
    let w = finished(&t, &a, &p, "a dog", &bytes(2000, 121)).await;
    archive_due(&t).await;
    let j = job(&t, w.id).await;
    assert_eq!((j.state, j.attempt), (0, 1), "{j:?}");
    make_due(&t, w.id).await;
    archive_due(&t).await;
    assert!(archived(&t, w.id).await.generation);
    assert_eq!(g.count(Kind::RefreshToken), refreshes + 1);

    // Google refuses the stored sign-in (the owner removed the app's access): once the kept access token is gone,
    // uploads pause 15 minutes and the job waits without spending a try
    g.remove_access();
    archive(&t).forget_token().await;
    let x = finished(&t, &a, &p, "a cow", &bytes(2000, 122)).await;
    archive_due(&t).await;
    let j = job(&t, x.id).await;
    assert_eq!((j.state, j.attempt), (0, 0), "{j:?}");
    assert!((j.wait_s - 900.0).abs() < 5.0, "{j:?}");
    let (paused, last) = pause_of(&t).await;
    assert!((paused.unwrap() - 900.0).abs() < 5.0);
    assert_eq!(last.as_deref(), Some("Google refused the stored sign-in. Run takes-server drive connect again."));
    assert_eq!(audits(&t, "drive_signin_refused").await.len(), 1);

    // connecting again fixes it; then a full Drive pauses uploads an hour
    connect(&t, None).await.unwrap();
    let y = finished(&t, &a, &p, "a pig", &bytes(2000, 123)).await;
    g.fail_named(Kind::UploadMultipart, &y.mp4(), Fault::Reason(403, "storageQuotaExceeded"), 1);
    drive::archive::enqueue(&t.db).await.unwrap();
    sqlx::query("UPDATE archive_jobs SET run_after = now() + interval '1 hour' WHERE generation_id <> $1").bind(y.id).execute(&t.db).await.unwrap();
    assert!(turn(&t).await);
    let j = job(&t, y.id).await;
    assert_eq!((j.state, j.attempt), (0, 0), "{j:?}");
    assert!((j.wait_s - 3600.0).abs() < 5.0, "{j:?}");
    let (paused, last) = pause_of(&t).await;
    assert!((paused.unwrap() - 3600.0).abs() < 5.0);
    assert_eq!(last.as_deref(), Some("The Drive account is full."));
    assert_eq!(audits(&t, "drive_full").await.len(), 1);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_folder_deleted_in_drive_drops_the_caches_and_the_job_tries_again() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let h = t.upload_ref(&a.token, &png(40, 40), "png").await;
    let refs = [("image", h.as_str(), "cat.png")];
    let v = finished_with(&t, &a, &p, "like @Image1", &refs, &bytes(2000, 130)).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    let count = |sql: &'static str| {
        let db = t.db.clone();
        async move { sqlx::query_scalar::<_, i64>(sql).fetch_one(&db).await.unwrap() }
    };
    assert!(count("SELECT count(*) FROM drive_folders").await > 0);
    // someone deletes the project's folder in Drive; the caches still name it
    let old = g.child(&g.archive_root().id, "Spring Ads");
    g.remove_in_drive(&old.id);
    let w = finished_with(&t, &a, &p, "like @Image1 again", &refs, &bytes(2000, 131)).await;
    archive_due(&t).await;
    let j = job(&t, w.id).await;
    assert_eq!((j.state, j.attempt), (0, 1), "the 404 is retried: {j:?}");
    assert!(j.folder_id.is_none() && !j.refs_done, "the job starts its parts again: {j:?}");
    assert_eq!(count("SELECT count(*) FROM drive_folders").await, 0, "the folder cache was dropped");
    assert_eq!(count("SELECT count(*) FROM drive_projects").await, 0, "the project's place was dropped");
    assert_eq!(count("SELECT count(*) FROM drive_refs").await, 0, "the project's reference copies were dropped");
    make_due(&t, w.id).await;
    archive_due(&t).await;
    assert!(archived(&t, w.id).await.generation);
    let project = g.child(&g.archive_root().id, "Spring Ads");
    assert_ne!(project.id, old.id, "a new project folder");
    let folder = video_folder(&g, "Spring Ads", &w);
    assert_eq!(g.named(&folder.id, &w.mp4()).len(), 1);
    assert_eq!(g.children(&g.child(&project.id, "_references").id).len(), 1, "the reference was copied again");
    assert_eq!(g.child(&project.id, "_index").rows.len(), 2);
    g.assert_nothing_deleted();
}
