mod common;

use common::*;
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::http::projects::project_view;
use uuid::Uuid;

fn id_of(v: &Value) -> Uuid {
    v["id"].as_str().expect("an id").parse().expect("a uuid")
}

#[tokio::test]
async fn create_then_the_same_name_is_taken_and_names_the_project() {
    let t = app().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let (s, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "  Joint drops "})).await;
    assert_eq!((s, p["name"].as_str(), p["archived"].as_bool()), (StatusCode::CREATED, Some("Joint drops"), Some(false)));
    assert!(p["seq"].as_i64().unwrap() > 0 && p["created_at"].as_i64().unwrap() > 0, "{p}");
    let (s, e) = t.post(Some(&a.token), "/v1/projects", json!({"name": "joint DROPS"})).await;
    assert_eq!((s, &e["error"]["code"], &e["error"]["id"]), (StatusCode::CONFLICT, &json!("name_taken"), &p["id"]));
    assert_eq!(e["error"]["message"], "You already have a project with that name.");
    // another editor may reuse the name
    assert_eq!(t.post(Some(&b.token), "/v1/projects", json!({"name": "Joint drops"})).await.0, StatusCode::CREATED);
    // the maker is the first member, and the audit log says so
    let members: i64 = sqlx::query_scalar("SELECT count(*) FROM project_members WHERE project_id = $1 AND user_id = $2")
        .bind(id_of(&p))
        .bind(a.id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert_eq!(members, 1);
    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'project_%' ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(actions, ["project_created", "project_created"]);
}

#[tokio::test]
async fn names_follow_the_clients_rules() {
    let t = app().await;
    let a = t.editor("ann").await;
    for name in ["", "   "] {
        let (s, e) = t.post(Some(&a.token), "/v1/projects", json!({"name": name})).await;
        assert_eq!((s, &e["error"]["code"], &e["error"]["message"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("bad_name"), &json!("Give the project a name.")));
    }
    let (s, e) = t.post(Some(&a.token), "/v1/projects", json!({"name": "x".repeat(61)})).await;
    assert_eq!(
        (s, &e["error"]["code"], &e["error"]["message"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("bad_name"), &json!("A project name can have up to 60 characters."))
    );
    assert_eq!(t.post(Some(&a.token), "/v1/projects", json!({"name": "y".repeat(60)})).await.0, StatusCode::CREATED);
    // 60 characters, not 60 bytes
    assert_eq!(t.post(Some(&a.token), "/v1/projects", json!({"name": "\u{e9}".repeat(60)})).await.0, StatusCode::CREATED);
    // an archived project still holds its name
    let (_, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "Old"})).await;
    let archived = t.patch(Some(&a.token), &format!("/v1/projects/{}", p["id"].as_str().unwrap()), json!({"archived": true})).await;
    assert_eq!(archived.0, StatusCode::OK);
    assert_eq!(t.post(Some(&a.token), "/v1/projects", json!({"name": "old"})).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn creates_of_one_name_at_once_make_one_project() {
    let t = app().await;
    let a = t.editor("ann").await;
    for round in 0..3 {
        let name = format!("Race {round}");
        let upper = name.to_uppercase();
        let (r1, r2, r3, r4, r5, r6) = tokio::join!(
            t.post(Some(&a.token), "/v1/projects", json!({"name": name})),
            t.post(Some(&a.token), "/v1/projects", json!({"name": upper})),
            t.post(Some(&a.token), "/v1/projects", json!({"name": name})),
            t.post(Some(&a.token), "/v1/projects", json!({"name": upper})),
            t.post(Some(&a.token), "/v1/projects", json!({"name": name})),
            t.post(Some(&a.token), "/v1/projects", json!({"name": upper})),
        );
        let answers = [r1, r2, r3, r4, r5, r6];
        let created = answers.iter().filter(|(s, _)| *s == StatusCode::CREATED).count();
        let taken = answers.iter().filter(|(s, b)| *s == StatusCode::CONFLICT && b["error"]["code"] == "name_taken").count();
        assert_eq!((created, taken), (1, 5), "{answers:?}");
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE lower(name) = lower($1)").bind(&name).fetch_one(&t.db).await.unwrap();
        assert_eq!(rows, 1);
    }
}

#[tokio::test]
async fn archive_is_per_member_and_rename_is_for_the_maker() {
    let t = app().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let c = t.editor("cy").await;
    let boss = t.user("boss", Role::Manager).await;
    let (_, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "Shared"})).await;
    let id = id_of(&p);
    let path = format!("/v1/projects/{id}");
    admin::add_member(&t.db, id, "bo@test.local").await.unwrap();
    admin::add_member(&t.db, id, "boss@test.local").await.unwrap();

    let (s, view) = t.patch(Some(&b.token), &path, json!({"archived": true})).await;
    assert_eq!((s, view["archived"].as_bool()), (StatusCode::OK, Some(true)));
    assert!(project_view(&t.db, id, b.id).await.unwrap().archived);
    assert!(!project_view(&t.db, id, a.id).await.unwrap().archived);
    let (s, view) = t.patch(Some(&b.token), &path, json!({"archived": false})).await;
    assert_eq!((s, view["archived"].as_bool()), (StatusCode::OK, Some(false)));

    let (s, e) = t.patch(Some(&b.token), &path, json!({"name": "X"})).await;
    assert_eq!((s, &e["error"]["code"]), (StatusCode::FORBIDDEN, &json!("not_owner")));
    assert_eq!(e["error"]["message"], "Only the person who made this project can rename it.");
    let (s, e) = t.patch(Some(&b.token), &path, json!({"name": ""})).await;
    assert_eq!((s, &e["error"]["code"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("bad_name")));

    let (s, view) = t.patch(Some(&a.token), &path, json!({"name": "  Renamed "})).await;
    assert_eq!((s, view["name"].as_str()), (StatusCode::OK, Some("Renamed")));
    let (s, view) = t.patch(Some(&boss.token), &path, json!({"name": "By boss"})).await;
    assert_eq!((s, view["name"].as_str()), (StatusCode::OK, Some("By boss")));

    let (s, e) = t.patch(Some(&c.token), &path, json!({"archived": true})).await;
    assert_eq!((s, &e["error"]["code"]), (StatusCode::FORBIDDEN, &json!("not_member")));
    assert_eq!(e["error"]["message"], "You are not a member of that project.");
    let (s, e) = t.patch(Some(&a.token), &format!("/v1/projects/{}", Uuid::new_v4()), json!({"archived": true})).await;
    assert_eq!((s, &e["error"]["code"]), (StatusCode::NOT_FOUND, &json!("not_found")));

    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'project_%' OR action = 'member_added' ORDER BY id")
        .fetch_all(&t.db)
        .await
        .unwrap();
    assert_eq!(
        actions,
        ["project_created", "member_added", "member_added", "project_archived", "project_archived", "project_renamed", "project_renamed"]
    );
}

#[tokio::test]
async fn adding_a_member_raises_the_seq_that_member_sees() {
    let t = app().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let (_, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "Seq"})).await;
    let id = id_of(&p);
    let seen = p["seq"].as_i64().unwrap();
    admin::add_member(&t.db, id, "bo@test.local").await.unwrap();
    let bv = project_view(&t.db, id, b.id).await.unwrap();
    assert!(bv.seq > seen, "{} > {seen}", bv.seq);
    // adding twice is harmless
    admin::add_member(&t.db, id, "BO@test.local").await.unwrap();
    assert_eq!(project_view(&t.db, id, b.id).await.unwrap().seq, bv.seq);
    // unknown people and projects are refused
    assert_eq!(admin::add_member(&t.db, id, "nobody@test.local").await.unwrap_err().status, StatusCode::NOT_FOUND);
    assert_eq!(admin::add_member(&t.db, Uuid::new_v4(), "bo@test.local").await.unwrap_err().status, StatusCode::NOT_FOUND);
    // a non-member has no view
    let c = t.editor("cy").await;
    assert_eq!(project_view(&t.db, id, c.id).await.unwrap_err().code, "not_member");
}

#[tokio::test]
async fn a_rename_with_archive_and_an_archive_at_once_both_finish() {
    // the rename writes two seq-bearing rows; without the seq lock first it can deadlock with an archive-only PATCH
    let t = app().await;
    let a = t.editor("ann").await;
    let (_, p) = t.post(Some(&a.token), "/v1/projects", json!({"name": "Shared"})).await;
    let path = format!("/v1/projects/{}", id_of(&p));
    for n in 0..20 {
        let both = t.patch(Some(&a.token), &path, json!({"name": format!("Name {n}"), "archived": n % 2 == 0}));
        let archive = t.patch(Some(&a.token), &path, json!({"archived": n % 2 == 1}));
        let ((s1, v1), (s2, v2)) = tokio::join!(both, archive);
        assert_eq!((s1, s2), (StatusCode::OK, StatusCode::OK), "round {n}: {v1} {v2}");
    }
}
