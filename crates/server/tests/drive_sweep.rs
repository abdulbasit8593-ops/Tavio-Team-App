//! The daily sweep of server-disk originals and `GET /v1/generations/{id}/original` once the original is only in Drive.
//! Against the fake Google; the sweep is run once through `sweep_now` instead of waiting a day.

mod common;

use std::path::PathBuf;

use common::drive::*;
use common::google::*;
use common::*;
use takes_core::types::{Hash128, MediaKind};
use takes_server::drive;
use takes_server::worker;
use uuid::Uuid;

/// The archived original was verified `days` days ago.
async fn archived_days_ago(t: &TestApp, id: Uuid, days: i32) {
    sqlx::query("UPDATE outputs SET archived_at = now() - make_interval(days => $2) WHERE generation_id = $1 AND kind = 'original' AND ord = 0")
        .bind(id)
        .bind(days)
        .execute(&t.db)
        .await
        .unwrap();
}

async fn sweep(t: &TestApp) -> u64 {
    drive::archive::sweep_now(&t.state, &archive(t)).await.expect("the sweep")
}

fn original(t: &TestApp, id: Uuid) -> PathBuf {
    worker::original_path(t.media.path(), id)
}

/// Every other file a finished video has on the server: its poster, preview and proxy, an extra result file (ord 1)
/// and a last frame, each with its `outputs` row. Their paths.
async fn other_files(t: &TestApp, id: Uuid, seed: u8) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (n, (kind, media)) in [("poster", MediaKind::Poster), ("preview", MediaKind::Preview), ("proxy", MediaKind::Proxy)].into_iter().enumerate() {
        let bytes = bytes(500 + n, seed.wrapping_add(n as u8));
        let hash = Hash128::of(&bytes);
        let path = t.state.store.path(media, hash);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        sqlx::query("INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes) VALUES ($1, $2, 0, $3, $4, $5)")
            .bind(id)
            .bind(kind)
            .bind(&hash.0[..])
            .bind(path.to_string_lossy().into_owned())
            .bind(bytes.len() as i64)
            .execute(&t.db)
            .await
            .unwrap();
        paths.push(path);
    }
    for (kind, path) in [("original", worker::extra_path(t.media.path(), id, 1)), ("last_frame", worker::last_frame_path(t.media.path(), id, 0))] {
        let bytes = bytes(700, seed.wrapping_add(9));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let ord = if kind == "original" { 1 } else { 0 };
        sqlx::query("INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(id)
            .bind(kind)
            .bind(ord)
            .bind(&Hash128::of(&bytes).0[..])
            .bind(path.to_string_lossy().into_owned())
            .bind(bytes.len() as i64)
            .execute(&t.db)
            .await
            .unwrap();
        paths.push(path);
    }
    paths
}

#[tokio::test]
async fn the_sweep_removes_only_old_verified_originals_after_checking_drive_again() {
    let (t, g) = connected_app(|c| c.archive_keep_days = 10).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let old = finished(&t, &a, &p, "old", &bytes(3000, 1)).await;
    let young = finished(&t, &a, &p, "young", &bytes(3000, 2)).await;
    let fresh = finished(&t, &a, &p, "fresh", &bytes(3000, 3)).await;
    let others = other_files(&t, old.id, 40).await;
    assert_eq!(archive_due(&t).await, 3);
    // never archived: an old finished video whose job failed stays whatever its age
    let stuck = finished(&t, &a, &p, "stuck", &bytes(3000, 4)).await;
    g.fail_named(Kind::UploadMultipart, &stuck.mp4(), Fault::Status(503), 1);
    archive_due(&t).await;
    archived_days_ago(&t, old.id, 11).await;
    archived_days_ago(&t, young.id, 9).await;
    let old_copy = archived(&t, old.id).await.drive_id.unwrap();

    assert_eq!(sweep(&t).await, 1);
    // Drive's copy of the old one was checked again before the server's file went
    let gets: Vec<String> = g.calls().iter().filter(|c| c.kind == Kind::Get).map(|c| c.path.clone()).collect();
    assert_eq!(gets, vec![format!("/drive/v3/files/{old_copy}")], "only the old copy was checked");
    assert!(!original(&t, old.id).exists(), "the old original left the server's disk");
    let arch = archived(&t, old.id).await;
    assert!(arch.removed && arch.generation && arch.output, "{arch:?}");
    // its poster, preview, proxy, extra file and last frame stay, and so do their rows
    for path in &others {
        assert!(path.exists(), "{} was removed", path.display());
    }
    let removed: Vec<(String, i32)> =
        sqlx::query_as("SELECT kind, ord FROM outputs WHERE removed_at IS NOT NULL ORDER BY 1, 2").fetch_all(&t.db).await.unwrap();
    assert_eq!(removed, vec![("original".to_string(), 0)]);
    // younger copies and videos not archived stay on the server
    for v in [&young, &fresh, &stuck] {
        assert!(original(&t, v.id).exists(), "{}", v.short);
        assert!(!archived(&t, v.id).await.removed, "{}", v.short);
    }
    // a second sweep has nothing to do and asks Drive nothing about what is already gone
    assert_eq!(sweep(&t).await, 0);
    assert_eq!(g.count(Kind::Get), 1);
    // nothing in Drive was deleted: the old copy is still there
    assert!(g.file(&old_copy).is_some_and(|f| f.bytes == old.bytes));
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_copy_gone_trashed_or_changed_in_drive_is_archived_again_and_the_server_keeps_its_file() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let gone = finished(&t, &a, &p, "gone", &bytes(3000, 10)).await;
    let trashed = finished(&t, &a, &p, "trashed", &bytes(3000, 11)).await;
    let changed = finished(&t, &a, &p, "changed", &bytes(3000, 12)).await;
    archive_due(&t).await;
    let mut copies = Vec::new();
    for v in [&gone, &trashed, &changed] {
        archived_days_ago(&t, v.id, 31).await;
        copies.push(archived(&t, v.id).await.drive_id.unwrap());
    }
    g.remove_in_drive(&copies[0]);
    g.trash_in_drive(&copies[1]);
    g.change_in_drive(&copies[2], &bytes(3000, 13));
    let before = cursor(&t).await;

    assert_eq!(sweep(&t).await, 0, "no original leaves the server while its copy is not right");
    for v in [&gone, &trashed, &changed] {
        assert!(original(&t, v.id).exists(), "{}: the server keeps its file", v.short);
        let arch = archived(&t, v.id).await;
        assert!(!arch.generation && !arch.output && !arch.removed && arch.drive_id.is_none() && arch.drive_md5.is_none(), "{}: {arch:?}", v.short);
        let j = job(&t, v.id).await;
        assert_eq!((j.state, j.attempt, j.video_id.as_deref(), j.folder_id.as_deref()), (0, 0, None, None), "{}: {j:?}", v.short);
        assert!(j.wait_s <= 0.5, "{}: due at once: {j:?}", v.short);
        assert_eq!(j.last_error.as_deref(), Some("the Drive copy was gone; archived again"));
    }
    // the editor's app hears that the videos are not archived any more
    let page = changes(&t, &a, before).await;
    let shown: Vec<(String, bool)> =
        page["generations"].as_array().unwrap().iter().map(|g| (g["id"].as_str().unwrap().to_string(), g["archived"].as_bool().unwrap())).collect();
    for v in [&gone, &trashed, &changed] {
        assert!(shown.contains(&(v.id.to_string(), false)), "{}: {shown:?}", v.short);
    }

    // archived again: a new copy each, checked like the first, and a record that links the new copy
    assert_eq!(archive_due(&t).await, 3);
    for (v, old) in [&gone, &trashed, &changed].into_iter().zip(&copies) {
        let arch = archived(&t, v.id).await;
        assert!(arch.generation && arch.output, "{}", v.short);
        let id = arch.drive_id.unwrap();
        assert_ne!(&id, old, "{}: a new copy", v.short);
        assert!(g.file(&id).unwrap().bytes == v.bytes);
        let j = job(&t, v.id).await;
        let record: Value = serde_json::from_slice(&g.file(j.json_id.as_deref().unwrap()).unwrap().bytes).unwrap();
        assert_eq!(record["video"]["link"], format!("https://drive.google.com/file/d/{id}/view").as_str(), "{}: the record links the new copy", v.short);
    }
    // the trashed and the changed copies are still in Drive: nothing there is deleted
    assert!(g.file(&copies[1]).is_some_and(|f| f.trashed));
    assert!(g.file(&copies[2]).is_some());
    let page = changes(&t, &a, before).await;
    assert!(page["generations"].as_array().unwrap().iter().all(|g| g["archived"] == true), "{page}");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_video_archived_again_keeps_its_one_index_row_with_the_new_link() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let gone = finished(&t, &a, &p, "gone", &bytes(3000, 60)).await;
    let trashed = finished(&t, &a, &p, "trashed", &bytes(3000, 61)).await;
    let changed = finished(&t, &a, &p, "changed", &bytes(3000, 62)).await;
    let kept = finished(&t, &a, &p, "kept", &bytes(3000, 63)).await;
    archive_due(&t).await;
    let sheet = || g.child(&g.child(&g.archive_root().id, "Spring Ads").id, "_index").rows;
    // the Id cell (the last column) of each row
    let ids = |rows: &[Vec<String>]| rows.iter().map(|r| r.get(5).cloned().unwrap_or_default()).collect::<Vec<String>>();
    let row_of = |rows: &[Vec<String>], v: &Video| rows.iter().filter(|r| r.get(5) == Some(&v.short)).cloned().collect::<Vec<Vec<String>>>();
    let before = sheet();
    assert_eq!(before.len(), 5, "the header and one row per video: {before:?}");
    let appends = g.count(Kind::SheetAppend);
    let mut copies = Vec::new();
    for v in [&gone, &trashed, &changed] {
        archived_days_ago(&t, v.id, 31).await;
        copies.push(archived(&t, v.id).await.drive_id.unwrap());
    }
    g.remove_in_drive(&copies[0]);
    g.trash_in_drive(&copies[1]);
    g.change_in_drive(&copies[2], &bytes(3000, 64));
    assert_eq!(sweep(&t).await, 0);

    // archived again; the first row written over is stored by Google but its answer is lost, and that job tries again
    g.fail(Kind::SheetUpdate, Fault::StoredThenStatus(503), 1);
    archive_due(&t).await;
    for v in [&gone, &trashed, &changed] {
        if job(&t, v.id).await.state == 0 {
            make_due(&t, v.id).await;
        }
    }
    archive_due(&t).await;
    let after = sheet();
    assert_eq!(after.len(), before.len(), "one row per video, written over, none added: {after:?}");
    assert_eq!(g.count(Kind::SheetAppend), appends, "no row was added");
    // in place: every row stands where it stood
    assert_eq!(ids(&after), ids(&before));
    for (v, old) in [&gone, &trashed, &changed].into_iter().zip(&copies) {
        assert_eq!(job(&t, v.id).await.state, 1, "{}", v.short);
        let new = archived(&t, v.id).await.drive_id.unwrap();
        assert_ne!(&new, old, "{}: a new copy", v.short);
        let (now, was) = (row_of(&after, v), row_of(&before, v));
        assert_eq!(now.len(), 1, "{}: {after:?}", v.short);
        assert_eq!(now[0][0], format!("https://drive.google.com/file/d/{new}/view"), "{}: the row links the new copy", v.short);
        assert_eq!(now[0][1..], was[0][1..], "{}: the rest of the row is as it was", v.short);
    }
    assert_eq!(row_of(&after, &kept), row_of(&before, &kept), "the row of a video still archived is untouched");
    let updates = g.updates();
    assert_eq!(updates.len(), 4, "three rows written over, one of them again after the lost answer: {updates:?}");
    assert!(updates.iter().all(|(_, option, _, _)| option.as_deref() == Some("RAW")), "{updates:?}");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_copy_that_cannot_be_checked_keeps_the_server_file_and_its_archive() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(3000, 30)).await;
    archive_due(&t).await;
    archived_days_ago(&t, v.id, 31).await;
    let copy = archived(&t, v.id).await.drive_id.unwrap();
    // Google busy or limiting: the server keeps its file for now and the video stays archived
    for fault in [Fault::Status(503), Fault::Reason(403, "rateLimitExceeded"), Fault::Status(400)] {
        g.fail(Kind::Get, fault.clone(), 1);
        assert_eq!(sweep(&t).await, 0, "{fault:?}");
        assert!(original(&t, v.id).exists(), "{fault:?}");
        let arch = archived(&t, v.id).await;
        assert!(arch.generation && !arch.removed && arch.drive_id.as_deref() == Some(copy.as_str()), "{fault:?}: {arch:?}");
        assert_eq!(job(&t, v.id).await.state, 1, "{fault:?}: not archived again");
    }
    // the kept access token was refused: the sweep stops, keeps the file, and the next one gets a new token
    g.expire_access_tokens();
    let refreshes = g.count(Kind::RefreshToken);
    assert_eq!(drive::archive::sweep_now(&t.state, &archive(&t)).await.unwrap_err(), "Google refused the access token");
    assert!(original(&t, v.id).exists());
    assert_eq!(sweep(&t).await, 1);
    assert_eq!(g.count(Kind::RefreshToken), refreshes + 1);
    assert!(!original(&t, v.id).exists());
    // without a connected account there is nothing to sweep
    drive::disconnect(&t.db, &t.state.cfg).await.unwrap();
    assert_eq!(sweep(&t).await, 0);
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_planner_sweeps_when_the_workers_start() {
    let (mut t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(3000, 50)).await;
    archive_due(&t).await;
    archived_days_ago(&t, v.id, 31).await;
    // the planner's first round sweeps (then once a day)
    t.start_workers();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while original(&t, v.id).exists() {
        assert!(std::time::Instant::now() < deadline, "the planner did not sweep within 20 s");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !archived(&t, v.id).await.removed {
        assert!(std::time::Instant::now() < deadline, "the removal was not written within 20 s");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(archived(&t, v.id).await.generation);
    t.stop_server().await;
    g.assert_nothing_deleted();
}

type Answer = (StatusCode, Vec<(String, String)>, Vec<u8>);

async fn raw(t: &TestApp, token: Option<&str>, path: &str) -> Answer {
    let mut req = t.http.get(format!("{}{path}", t.base));
    if let Some(tok) = token {
        req = req.header("authorization", format!("Bearer {tok}"));
    }
    let res = req.send().await.expect("the server answers");
    let status = res.status();
    let headers = res.headers().iter().map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string())).collect();
    (status, headers, res.bytes().await.expect("the body").to_vec())
}

fn header<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn the_original_streams_from_drive_once_the_server_copy_is_gone() {
    let logs = Logs::capture();
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(700_000, 20)).await;
    archive_due(&t).await;
    let path = format!("/v1/generations/{}/original", v.id);
    let (s, on_disk, body) = raw(&t, Some(&a.token), &path).await;
    assert_eq!((s, body == v.bytes), (StatusCode::OK, true));
    archived_days_ago(&t, v.id, 31).await;
    assert_eq!(sweep(&t).await, 1);
    assert!(!original(&t, v.id).exists());

    // from Drive, with the same headers as from the disk
    let (s, from_drive, body) = raw(&t, Some(&a.token), &path).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body == v.bytes, "the bytes are the original's");
    assert_eq!(g.count(Kind::Media), 1);
    for name in ["content-type", "content-length", "content-disposition", "x-content-type-options"] {
        assert_eq!(header(&from_drive, name), header(&on_disk, name), "{name}");
    }
    assert_eq!(header(&from_drive, "content-disposition"), Some(format!("attachment; filename=\"{}.mp4\"", v.short).as_str()));
    let copy = archived(&t, v.id).await.drive_id.unwrap();
    for (k, val) in &from_drive {
        assert!(!val.contains(&copy) && !val.contains("drive.google.com"), "the header {k} names Drive's file");
    }

    // the same owner check: another editor gets the same 404 as for a video nobody has, and no token gets 401
    let (sb, _, body_b) = raw(&t, Some(&b.token), &path).await;
    let (su, _, body_u) = raw(&t, Some(&b.token), &format!("/v1/generations/{}/original", Uuid::new_v4())).await;
    assert_eq!((sb, su), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(body_b, body_u);
    assert_eq!(raw(&t, None, &path).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(g.count(Kind::Media), 1, "Drive is asked only for the owner");

    // Drive answers with an error: 503 archive_unavailable, naming nothing in Drive
    for fault in [Fault::Status(503), Fault::Reason(403, "rateLimitExceeded")] {
        g.fail(Kind::Media, fault.clone(), 1);
        let (s, _, body) = raw(&t, Some(&a.token), &path).await;
        let e: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("archive_unavailable")), "{fault:?}: {e}");
        assert_eq!(e["error"]["message"], "This video is kept in the archive, which cannot be reached right now. Try again in a few minutes.");
        assert!(!e.to_string().contains(&copy), "{fault:?}");
    }
    // Drive says the copy is not there: it is gone for good (410 original_gone), naming nothing in Drive either
    g.fail(Kind::Media, Fault::Status(404), 1);
    let (s, _, body) = raw(&t, Some(&a.token), &path).await;
    let e: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::GONE, Some("original_gone")), "{e}");
    assert_eq!(e["error"]["message"], "The original of this video was deleted from the archive.");
    assert!(!e.to_string().contains(&copy));
    // a download sent elsewhere is never followed off Google's https hosts (where the token could not go anyway)
    for to in [format!("{}/stolen?from=drive", g.base), "https://127.0.0.1:1/elsewhere".to_string()] {
        g.fail(Kind::Media, Fault::Redirect(to.clone()), 1);
        let (s, _, body) = raw(&t, Some(&a.token), &path).await;
        let e: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("archive_unavailable")), "{to}: {e}");
    }
    assert!(g.calls().iter().all(|c| !c.path.contains("stolen")), "the redirect was followed");
    // Drive cannot be reached at all
    g.go_down();
    let (s, _, body) = raw(&t, Some(&a.token), &path).await;
    let e: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("archive_unavailable")), "{e}");
    // the owner of another video still gets a 404, not a 503
    assert_eq!(raw(&t, Some(&b.token), &path).await.0, StatusCode::NOT_FOUND);

    let refresh = g.refresh_tokens().pop().unwrap();
    let mut secrets = vec![("refresh token", refresh.as_str()), ("client secret", CLIENT_SECRET)];
    let access = g.access_tokens();
    secrets.extend(access.iter().map(|a| ("access token", a.as_str())));
    assert_no_secret(&logs.text(), &secrets, "the logs");
    g.assert_nothing_deleted();
}

/// The error body of an answer: (code, message).
fn error_of(body: &[u8]) -> (String, String) {
    let e: Value = serde_json::from_slice(body).unwrap_or_else(|_| panic!("an error body: {}", String::from_utf8_lossy(body)));
    (e["error"]["code"].as_str().unwrap_or("").to_string(), e["error"]["message"].as_str().unwrap_or("").to_string())
}

const GONE_WORDS: &str = "The original of this video was deleted from the archive.";

#[tokio::test]
async fn an_original_deleted_in_drive_answers_gone_and_never_try_again() {
    let logs = Logs::capture();
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(3000, 70)).await;
    let w = finished(&t, &a, &p, "a dog", &bytes(3000, 71)).await;
    archive_due(&t).await;
    for x in [&v, &w] {
        archived_days_ago(&t, x.id, 31).await;
    }
    assert_eq!(sweep(&t).await, 2, "both originals are only in Drive now");
    let path = |x: &Video| format!("/v1/generations/{}/original", x.id);
    let copy = archived(&t, v.id).await.drive_id.unwrap();

    // someone deleted the copy for good in Drive: 410 original_gone, one plain sentence that names nothing in Drive
    g.remove_in_drive(&copy);
    let (s, _, body) = raw(&t, Some(&a.token), &path(&v)).await;
    assert_eq!((s, error_of(&body)), (StatusCode::GONE, ("original_gone".to_string(), GONE_WORDS.to_string())));
    let text = String::from_utf8_lossy(&body).to_lowercase();
    for bad in [copy.to_lowercase().as_str(), "drive.google.com", "google", PROVIDER, "cost", "price", "usd", "$"] {
        assert!(!text.contains(bad), "the answer holds {bad:?}: {text}");
    }
    // the log names the video, as a warning
    assert!(logs.text().lines().any(|l| l.contains("WARN") && l.contains(&v.id.to_string()) && l.contains("deleted")), "{}", logs.text());
    // only the owner learns it: another editor gets the same 404 as for a video nobody has, and Drive is not asked
    let media = g.count(Kind::Media);
    let (sb, _, body_b) = raw(&t, Some(&b.token), &path(&v)).await;
    let (su, _, body_u) = raw(&t, Some(&b.token), &format!("/v1/generations/{}/original", Uuid::new_v4())).await;
    assert_eq!((sb, su), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(body_b, body_u);
    assert_eq!(g.count(Kind::Media), media);

    // every other Drive failure can pass: 503 archive_unavailable, as before
    let unavailable = (
        StatusCode::SERVICE_UNAVAILABLE,
        ("archive_unavailable".to_string(), "This video is kept in the archive, which cannot be reached right now. Try again in a few minutes.".to_string()),
    );
    for fault in [Fault::Status(500), Fault::Status(503), Fault::Reason(403, "rateLimitExceeded"), Fault::RetryAfter(30)] {
        g.fail(Kind::Media, fault.clone(), 1);
        let (s, _, body) = raw(&t, Some(&a.token), &path(&w)).await;
        assert_eq!((s, error_of(&body)), unavailable, "{fault:?}");
    }
    // so does a sign-in Google refuses (the owner removed the app's access)
    g.remove_access();
    archive(&t).forget_token().await;
    let (s, _, body) = raw(&t, Some(&a.token), &path(&w)).await;
    assert_eq!((s, error_of(&body)), unavailable, "a refused sign-in");
    // the same Google account connected again: a copy it made earlier and that Drive says is not there is gone
    connect(&t, None).await.unwrap();
    g.fail(Kind::Media, Fault::Status(404), 1);
    let (s, _, body) = raw(&t, Some(&a.token), &path(&w)).await;
    assert_eq!((s, error_of(&body).0.as_str()), (StatusCode::GONE, "original_gone"));
    // a copy in Drive's trash still downloads: only "not found" is gone for good
    let w_copy = archived(&t, w.id).await.drive_id.unwrap();
    g.trash_in_drive(&w_copy);
    let (s, _, body) = raw(&t, Some(&a.token), &path(&w)).await;
    assert_eq!((s, body == w.bytes), (StatusCode::OK, true));

    let mut secrets = vec![("client secret", CLIENT_SECRET)];
    let (refresh, access) = (g.refresh_tokens(), g.access_tokens());
    secrets.extend(refresh.iter().map(|r| ("refresh token", r.as_str())));
    secrets.extend(access.iter().map(|a| ("access token", a.as_str())));
    assert_no_secret(&logs.text(), &secrets, "the logs");
    assert_no_secret(&String::from_utf8_lossy(&body), &secrets, "an answer");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_copy_another_google_account_made_is_not_called_deleted() {
    let (t, g) = connected_app(|_| {}).await;
    let a = t.editor("sara").await;
    let p = t.project(&a, "Spring Ads").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(3000, 72)).await;
    archive_due(&t).await;
    archived_days_ago(&t, v.id, 31).await;
    assert_eq!(sweep(&t).await, 1);
    // the owner connects a different Google account: Drive tells it the old account's copy is not there (with
    // `drive.file` an account sees only its own files), which does not mean the copy was deleted
    g.set_email("another-archive@example.com");
    connect(&t, None).await.unwrap();
    g.fail(Kind::Media, Fault::Status(404), 1);
    let (s, _, body) = raw(&t, Some(&a.token), &format!("/v1/generations/{}/original", v.id)).await;
    assert_eq!((s, error_of(&body).0.as_str()), (StatusCode::SERVICE_UNAVAILABLE, "archive_unavailable"));
    g.assert_nothing_deleted();
}
