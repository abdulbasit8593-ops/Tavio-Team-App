mod common;

use std::time::Duration;

use common::*;
use takes_core::types::{Hash128, MediaKind};

/// A finished generation of `a` in `project`: its id and its short id.
async fn finished(t: &TestApp, a: &TestUser, project: &str) -> (String, String) {
    let (s, g) = t.submit(a, project, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = g["id"].as_str().expect("an id").to_string();
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    let short = row["short_id"].as_str().expect("a short id").to_string();
    (id, short)
}

async fn hash_of(t: &TestApp, id: &str, kind: &str) -> String {
    let h: Vec<u8> = sqlx::query_scalar("SELECT hash FROM outputs WHERE generation_id = $1::uuid AND kind = $2 AND ord = 0")
        .bind(id)
        .bind(kind)
        .fetch_one(&t.db)
        .await
        .expect("the output row");
    Hash128(h.try_into().expect("16 bytes")).to_hex()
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
async fn the_owner_gets_the_bytes_and_nobody_else_learns_anything() {
    let mut t = app().await;
    t.with_standin(300).await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Drops").await;
    t.start_workers();
    let (id, short) = finished(&t, &a, &p).await;

    for (kind, ctype) in [("poster", "image/webp"), ("preview", "video/mp4"), ("proxy", "video/mp4")] {
        let hex = hash_of(&t, &id, kind).await;
        let path = format!("/v1/media/{kind}/{hex}");
        let (s, h, body) = raw(&t, Some(&a.token), &path).await;
        assert_eq!(s, StatusCode::OK, "{kind}");
        assert_eq!(Hash128::of(&body).to_hex(), hex, "{kind}: the bytes are the file asked for");
        assert_eq!(header(&h, "content-type"), Some(ctype));
        assert_eq!(header(&h, "content-length"), Some(body.len().to_string().as_str()));
        assert_eq!(header(&h, "cache-control"), Some("private, max-age=31536000, immutable"));
        assert_eq!(header(&h, "x-content-type-options"), Some("nosniff"));

        // b asks for a's hash: 404, and the answer is the same as for a hash nobody has
        let (sb, _, body_b) = raw(&t, Some(&b.token), &path).await;
        let unknown = format!("/v1/media/{kind}/{}", "ab".repeat(16));
        let (su, _, body_u) = raw(&t, Some(&b.token), &unknown).await;
        assert_eq!((sb, su), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND), "{kind}");
        assert_eq!(body_b, body_u, "{kind}: a hash that exists answers like one that does not");
        assert!(String::from_utf8_lossy(&body_b).contains("not_found"));
        // no token
        assert_eq!(raw(&t, None, &path).await.0, StatusCode::UNAUTHORIZED, "{kind}");
        // a hash of another kind asked under this kind is not found either
        let other = if kind == "poster" { "proxy" } else { "poster" };
        let wrong = format!("/v1/media/{other}/{hex}");
        assert_eq!(raw(&t, Some(&a.token), &wrong).await.0, StatusCode::NOT_FOUND, "{kind} hash under {other}");
    }
    // kinds and hashes that cannot name a file
    let hex = hash_of(&t, &id, "poster").await;
    for path in [
        format!("/v1/media/original/{hex}"),
        "/v1/media/poster/..%2Fx".to_string(),
        "/v1/media/poster/..".to_string(),
        format!("/v1/media/poster/{}", hex.to_uppercase()),
        format!("/v1/media/poster/{}", &hex[..30]),
        format!("/v1/media/poster/{hex}00"),
        format!("/v1/media/..%2Fposter/{hex}"),
    ] {
        assert_eq!(raw(&t, Some(&a.token), &path).await.0, StatusCode::NOT_FOUND, "{path}");
    }

    // the original
    let path = format!("/v1/generations/{id}/original");
    let (s, h, body) = raw(&t, Some(&a.token), &path).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, std::fs::read(&t.standin_samples()[0]).expect("the provider's file"));
    assert_eq!(header(&h, "content-type"), Some("video/mp4"));
    assert_eq!(header(&h, "content-length"), Some(body.len().to_string().as_str()));
    assert_eq!(header(&h, "content-disposition"), Some(format!("attachment; filename=\"{short}.mp4\"").as_str()));
    assert_eq!(header(&h, "x-content-type-options"), Some("nosniff"));
    let (sb, _, body_b) = raw(&t, Some(&b.token), &path).await;
    let (su, _, body_u) = raw(&t, Some(&b.token), &format!("/v1/generations/{}/original", uuid::Uuid::new_v4())).await;
    assert_eq!((sb, su), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(body_b, body_u);
    assert_eq!(raw(&t, Some(&a.token), "/v1/generations/not-an-id/original").await.0, StatusCode::NOT_FOUND);
    assert_eq!(raw(&t, None, &path).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_original_is_the_main_result_not_an_extra_file() {
    let mut t = app().await;
    t.with_standin(300).await; // gives the request a route; the workers stay off
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    let (s, g) = t.submit(&a, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = g["id"].as_str().unwrap().to_string();
    let uid: uuid::Uuid = id.parse().unwrap();
    // done by hand, with a main file (ord 0) and an extra one (ord 1) of different bytes
    sqlx::query("UPDATE generations SET state = 2 WHERE id = $1").bind(uid).execute(&t.db).await.unwrap();
    for (ord, bytes) in [(0i32, b"the main result".to_vec()), (1, b"its last frame".to_vec())] {
        let path = if ord == 0 {
            takes_server::worker::original_path(t.media.path(), uid)
        } else {
            takes_server::worker::extra_path(t.media.path(), uid, 1)
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        sqlx::query("INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes) VALUES ($1, 'original', $2, $3, $4, $5)")
            .bind(uid)
            .bind(ord)
            .bind(&Hash128::of(&bytes).0[..])
            .bind(path.to_string_lossy().into_owned())
            .bind(bytes.len() as i64)
            .execute(&t.db)
            .await
            .unwrap();
    }
    let (s, _, body) = raw(&t, Some(&a.token), &format!("/v1/generations/{id}/original")).await;
    assert_eq!((s, body.as_slice()), (StatusCode::OK, &b"the main result"[..]));
}

#[tokio::test]
async fn a_missing_file_answers_like_an_unknown_one() {
    let mut t = app().await;
    t.with_standin(300).await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    t.start_workers();
    let (id, _) = finished(&t, &a, &p).await;
    let hex = hash_of(&t, &id, "proxy").await;
    let file = t.state.store.path(MediaKind::Proxy, Hash128::from_hex(&hex).unwrap());
    std::fs::remove_file(&file).expect("remove the file");
    let (s1, _, b1) = raw(&t, Some(&a.token), &format!("/v1/media/proxy/{hex}")).await;
    let (s2, _, b2) = raw(&t, Some(&a.token), &format!("/v1/media/proxy/{}", "cd".repeat(16))).await;
    assert_eq!((s1, s2), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(b1, b2);
    let original = takes_server::worker::original_path(t.media.path(), id.parse().unwrap());
    std::fs::remove_file(original).expect("remove the original");
    let (s3, _, b3) = raw(&t, Some(&a.token), &format!("/v1/generations/{id}/original")).await;
    assert_eq!((s3, b3), (StatusCode::NOT_FOUND, b1));
}

#[tokio::test]
async fn an_unfinished_video_has_no_original() {
    let mut t = app_with(|c| c.job_timeout = Duration::from_secs(1)).await;
    t.with_standin(600).await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Drops").await;
    t.start_workers();
    let (s, g) = t.submit(&a, &p, "a cat #timeout").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = g["id"].as_str().unwrap().to_string();
    let path = format!("/v1/generations/{id}/original");
    // while it is queued or running
    let (s, body) = t.get(Some(&a.token), &path).await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("not_ready")), "{body}");
    // once it has failed
    t.wait_state(&id, 3, Duration::from_secs(15)).await;
    let (s, body) = t.get(Some(&a.token), &path).await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("not_ready")), "{body}");
    // someone else is told nothing about it, not even that it is unfinished
    assert_eq!(t.get(Some(&b.token), &path).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_reference_thumbnail_is_served_to_whoever_has_the_reference() {
    let t = app().await;
    let a = t.editor("ann").await;
    let c = t.editor("cy").await;
    let hash = t.upload_ref(&a.token, &png(720, 1280), "png").await;
    let thumb: Vec<u8> = sqlx::query_scalar("SELECT thumb_hash FROM ref_files WHERE hash = $1")
        .bind(&Hash128::from_hex(&hash).unwrap().0[..])
        .fetch_one(&t.db)
        .await
        .expect("a thumbnail");
    let thumb = Hash128(thumb.try_into().unwrap()).to_hex();
    let path = format!("/v1/media/poster/{thumb}");
    let (s, h, body) = raw(&t, Some(&a.token), &path).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(Hash128::of(&body).to_hex(), thumb);
    assert_eq!(header(&h, "content-type"), Some("image/webp"));
    assert_eq!(raw(&t, Some(&c.token), &path).await.0, StatusCode::NOT_FOUND);
    // a claim makes it theirs
    assert_eq!(t.post(Some(&c.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(raw(&t, Some(&c.token), &path).await.0, StatusCode::OK);
    // a reference's thumbnail is a poster only
    assert_eq!(raw(&t, Some(&a.token), &format!("/v1/media/proxy/{thumb}")).await.0, StatusCode::NOT_FOUND);
}
