//! The People screen's answers (manager side, 2026-11-14): `GET /v1/admin/people` lists everyone with what they spent
//! today, this week (from Monday) and this month by the budget time zone's calendar and in all (the ledger's settle
//! rows), the team's totals and the open invites; `PATCH /v1/admin/people/{id}` changes a person's name, key, role or
//! switch. Every manager answer is refused to editors (403) and to callers without a token (401); an editor's own
//! answers never carry a figure, a provider or a key.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::admin;
use takes_server::auth::Role;
use uuid::Uuid;

/// UTC+14 all year: its days never line up with UTC's, so an answer counted by the UTC calendar shows.
const TZ: &str = "Pacific/Kiritimati";

/// A person with this display name and a live session.
async fn person(t: &TestApp, local: &str, name: &str, role: Role) -> TestUser {
    let email = format!("{local}@test.local");
    let id = admin::create_user(&t.db, &email, name, role, &Uuid::new_v4().to_string()).await.expect("the person");
    let token = admin::session_for(&t.db, id, "test").await.expect("a session");
    TestUser { id, email, token }
}

/// A video of `user` made at the SQL time `at`, on `account` when given, and settled at `usd` then (its hold, the
/// hold's release and the settle, all at that time). Returns the generation id.
async fn spent_at(t: &TestApp, user: Uuid, account: Option<Uuid>, usd: f64, at: &str) -> Uuid {
    let project: Uuid =
        sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ('Spend', $1) RETURNING id").bind(user).fetch_one(&t.db).await.unwrap();
    let generation: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, provider_account_id, provider, model, mode, prompt, params,
           width, height, duration_ms, resolution, has_audio, state, created_at)
         VALUES ('g' || nextval('gen_short_seq'), gen_random_uuid()::text, $1, $2, $3, 'revana', 'seedance-2.5', 'text', 'a cat', '{{}}',
           720, 1280, 5000, 0, true, 2, {at})
         RETURNING id"
    )))
    .bind(user)
    .bind(project)
    .bind(account)
    .fetch_one(&t.db)
    .await
    .unwrap();
    let hold: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "INSERT INTO usage_ledger (kind, generation_id, user_id, project_id, provider_account_id, provider, model, amount_usd, at)
         VALUES ('hold', $1, $2, $3, $4, 'revana', 'seedance-2.5', $5::float8::numeric, {at}) RETURNING id"
    )))
    .bind(generation)
    .bind(user)
    .bind(project)
    .bind(account)
    .bind(usd)
    .fetch_one(&t.db)
    .await
    .unwrap();
    for kind in ["release", "settle"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO usage_ledger (kind, hold_id, generation_id, user_id, project_id, provider_account_id, provider, model, amount_usd, at)
             VALUES ($1, $2, $3, $4, $5, $6, 'revana', 'seedance-2.5', $7::float8::numeric, {at})"
        )))
        .bind(kind)
        .bind(hold)
        .bind(generation)
        .bind(user)
        .bind(project)
        .bind(account)
        .bind(usd)
        .execute(&t.db)
        .await
        .unwrap();
    }
    generation
}

/// Whether the SQL time `at` is today, in this week (ISO: from Monday) and in this month by the calendar of `TZ`,
/// worked out apart from the server's own way of finding the starts (a date cast, the ISO week number, the month's
/// text).
async fn falls(t: &TestApp, at: &str) -> (bool, bool, bool) {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT (({at}) AT TIME ZONE $1)::date = (now() AT TIME ZONE $1)::date,
                to_char(({at}) AT TIME ZONE $1, 'IYYY-IW') = to_char(now() AT TIME ZONE $1, 'IYYY-IW'),
                to_char(({at}) AT TIME ZONE $1, 'YYYY-MM') = to_char(now() AT TIME ZONE $1, 'YYYY-MM')"
    )))
    .bind(TZ)
    .fetch_one(&t.db)
    .await
    .unwrap()
}

/// Waits past `TZ`'s midnight when it is less than 15 s away, so the expected figures and the answer are read on the
/// same day.
async fn not_at_midnight(t: &TestApp) {
    let left: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM (date_trunc('day', now() AT TIME ZONE $1) + interval '1 day') - (now() AT TIME ZONE $1))::float8",
    )
    .bind(TZ)
    .fetch_one(&t.db)
    .await
    .unwrap();
    if left < 15.0 {
        tokio::time::sleep(Duration::from_secs_f64(left + 1.0)).await;
    }
}

/// Audit rows of `action`: (user, actor, subject, detail), in order.
async fn audits(t: &TestApp, action: &str) -> Vec<(Option<Uuid>, String, String, Value)> {
    sqlx::query_as("SELECT user_id, actor, subject, detail FROM audit_log WHERE action = $1 ORDER BY id").bind(action).fetch_all(&t.db).await.unwrap()
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

/// The person `id` in a people answer.
fn find<'a>(people: &'a Value, id: Uuid) -> &'a Value {
    people["people"].as_array().unwrap().iter().find(|p| p["id"] == id.to_string()).unwrap_or_else(|| panic!("{id} is not listed: {people}"))
}

#[tokio::test]
async fn everyone_is_listed_by_name_with_their_spend_the_team_and_the_open_invites() {
    let t = app_with(|c| c.budget_tz = TZ.to_string()).await;
    let boss = person(&t, "boss", "Boss Manager", Role::Manager).await;
    let zara = person(&t, "zara", "Zara Ali", Role::Editor).await;
    let adam = person(&t, "adam", "adam Smith", Role::Editor).await;
    let cfg = (*t.state.cfg).clone();
    let main = admin::add_provider(&t.db, &cfg, "revana", "Revana main", "https://api.revana.example", "rv-key-00000001", &json!({})).await.unwrap();
    sqlx::query("UPDATE users SET provider_account_id = $2 WHERE id = $1").bind(zara.id).bind(main).execute(&t.db).await.unwrap();
    not_at_midnight(&t).await;

    // the local day, the local Monday and the local 1st, each with a second either side; and one long ago
    let tz = format!("'{TZ}'");
    let now_there = format!("(now() AT TIME ZONE {tz})");
    let day0 = format!("(({now_there})::date::timestamp AT TIME ZONE {tz})");
    let week0 = format!("((({now_there})::date - (extract(isodow FROM {now_there})::int - 1))::timestamp AT TIME ZONE {tz})");
    let month0 = format!("(make_date(extract(year FROM {now_there})::int, extract(month FROM {now_there})::int, 1)::timestamp AT TIME ZONE {tz})");
    let rows = [
        (format!("{day0} + interval '1 second'"), 1.0),
        (format!("{day0} - interval '1 second'"), 2.0),
        (format!("{week0} + interval '1 second'"), 4.0),
        (format!("{week0} - interval '1 second'"), 8.0),
        (format!("{month0} + interval '1 second'"), 16.0),
        (format!("{month0} - interval '1 second'"), 32.0),
        ("now() - interval '400 days'".to_string(), 64.0),
    ];
    // the boundaries are where they should be (so the figures below test the server, not this test)
    assert_eq!(falls(&t, &rows[0].0).await.0, true);
    assert_eq!(falls(&t, &rows[1].0).await.0, false);
    assert_eq!(falls(&t, &rows[2].0).await.1, true);
    assert_eq!(falls(&t, &rows[3].0).await.1, false);
    assert_eq!(falls(&t, &rows[4].0).await.2, true);
    assert_eq!(falls(&t, &rows[5].0).await.2, false);
    let (mut today, mut week, mut month, mut videos_today) = (0.0, 0.0, 0.0, 0);
    for (at, usd) in &rows {
        spent_at(&t, zara.id, Some(main), *usd, at).await;
        let (d, w, m) = falls(&t, at).await;
        if d {
            today += usd;
            videos_today += 1;
        }
        if w {
            week += usd;
        }
        if m {
            month += usd;
        }
    }
    // a video still in the making (no charge yet) is the newest activity
    let project: Uuid = sqlx::query_scalar("SELECT project_id FROM generations WHERE user_id = $1 LIMIT 1").bind(zara.id).fetch_one(&t.db).await.unwrap();
    sqlx::query(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, model, mode, prompt, params, width, height, duration_ms, resolution,
           has_audio, created_at)
         VALUES ('g' || nextval('gen_short_seq'), 'making', $1, $2, 'seedance-2.5', 'text', 'a dog', '{}', 720, 1280, 5000, 0, true, now() - interval '1 minute')",
    )
    .bind(zara.id)
    .bind(project)
    .execute(&t.db)
    .await
    .unwrap();
    let zara_last: i64 = sqlx::query_scalar("SELECT (extract(epoch FROM max(created_at)) * 1000)::bigint FROM generations WHERE user_id = $1")
        .bind(zara.id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    spent_at(&t, adam.id, None, 0.5, "now() - interval '1 minute'").await;
    let adam_last: i64 = sqlx::query_scalar("SELECT (extract(epoch FROM max(created_at)) * 1000)::bigint FROM generations WHERE user_id = $1")
        .bind(adam.id)
        .fetch_one(&t.db)
        .await
        .unwrap();

    // invites: two open ones, and one each used, run out, taken back, and whose email has an account by now
    admin::create_named_invite(&t.db, &cfg, "nadia@x.co", Role::Editor, Some("Nadia Noor"), None).await.unwrap();
    admin::create_invite(&t.db, &cfg, "omar@x.co", Role::Manager, None).await.unwrap();
    sqlx::query("UPDATE invites SET created_at = now() - interval '1 hour' WHERE email = 'nadia@x.co'").execute(&t.db).await.unwrap();
    let used = admin::create_invite(&t.db, &cfg, "used@x.co", Role::Editor, None).await.unwrap();
    let (s, joined) = t
        .post(None, "/v1/invites/accept", json!({"token": used.rsplit('/').next().unwrap(), "name": "Used", "password": "long enough pw", "device": "pc"}))
        .await;
    assert_eq!(s, StatusCode::OK, "{joined}");
    admin::create_invite(&t.db, &cfg, "late@x.co", Role::Editor, None).await.unwrap();
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 second' WHERE email = 'late@x.co'").execute(&t.db).await.unwrap();
    admin::create_invite(&t.db, &cfg, "back@x.co", Role::Editor, None).await.unwrap();
    sqlx::query("UPDATE invites SET revoked_at = now() WHERE email = 'back@x.co'").execute(&t.db).await.unwrap();
    admin::create_invite(&t.db, &cfg, "made@x.co", Role::Editor, None).await.unwrap();
    admin::create_user(&t.db, "made@x.co", "Made Elsewhere", Role::Editor, "long enough pw").await.unwrap();
    let open: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT id, email, (extract(epoch FROM created_at) * 1000)::bigint, (extract(epoch FROM expires_at) * 1000)::bigint
           FROM invites WHERE email IN ('nadia@x.co', 'omar@x.co') ORDER BY created_at DESC",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();

    let (s, v) = t.get(Some(&boss.token), "/v1/admin/people").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // by name, whatever the case of its first letter
    let names: Vec<&str> = v["people"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["adam Smith", "Boss Manager", "Made Elsewhere", "Used", "Zara Ali"]);
    assert_eq!(
        *find(&v, zara.id),
        json!({"id": zara.id.to_string(), "name": "Zara Ali", "email": zara.email, "role": "editor", "disabled": false,
               "key_id": main.to_string(), "key_label": "Revana main",
               "spent_today_usd": today, "spent_week_usd": week, "spent_month_usd": month, "spent_total_usd": 127.0,
               "videos_today": videos_today, "videos_total": 7, "last_active_at": zara_last})
    );
    assert_eq!(
        *find(&v, adam.id),
        json!({"id": adam.id.to_string(), "name": "adam Smith", "email": adam.email, "role": "editor", "disabled": false, "key_id": null, "key_label": null,
               "spent_today_usd": 0.5, "spent_week_usd": 0.5, "spent_month_usd": 0.5, "spent_total_usd": 0.5,
               "videos_today": 1, "videos_total": 1, "last_active_at": adam_last})
    );
    assert_eq!(
        *find(&v, boss.id),
        json!({"id": boss.id.to_string(), "name": "Boss Manager", "email": boss.email, "role": "manager", "disabled": false, "key_id": null,
               "key_label": null, "spent_today_usd": 0.0, "spent_week_usd": 0.0, "spent_month_usd": 0.0, "spent_total_usd": 0.0,
               "videos_today": 0, "videos_total": 0, "last_active_at": null})
    );
    assert_eq!(v["team"], json!({"spent_today_usd": today + 0.5, "spent_week_usd": week + 0.5, "spent_month_usd": month + 0.5, "spent_total_usd": 127.5}));
    // the open invites only, newest first
    let invites: Vec<Value> = open
        .iter()
        .map(|(id, email, created, expires)| {
            let (name, role) = if email == "nadia@x.co" { (json!("Nadia Noor"), "editor") } else { (Value::Null, "manager") };
            json!({"id": id.to_string(), "name": name, "email": email, "role": role, "created_at": created, "expires_at": expires})
        })
        .collect();
    assert_eq!(v["invites"], json!(invites));
    assert_eq!(v["invites"][0]["email"], "omar@x.co");
    // an admin sees the same
    let root = person(&t, "root", "Root", Role::Admin).await;
    let (s, w) = t.get(Some(&root.token), "/v1/admin/people").await;
    assert_eq!((s, w["team"].clone()), (StatusCode::OK, v["team"].clone()));
}

#[tokio::test]
async fn every_manager_route_needs_a_manager_or_an_admin() {
    let t = app().await;
    let ed = t.editor("ed").await;
    let boss = t.user("boss", Role::Manager).await;
    let root = t.user("root", Role::Admin).await;
    let any = Uuid::new_v4();
    let routes: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", "/v1/admin/people".into(), None),
        ("PATCH", format!("/v1/admin/people/{}", ed.id), Some(json!({}))),
        ("POST", "/v1/admin/invites".into(), Some(json!({"name": "Sara Khan", "email": "sara@x.co", "role": "editor"}))),
        ("DELETE", format!("/v1/admin/invites/{any}"), None),
        ("GET", "/v1/admin/keys".into(), None),
        ("POST", "/v1/admin/keys".into(), Some(json!({"provider": "revana", "label": "x", "key": "made-up-key-123"}))),
        ("POST", format!("/v1/admin/keys/{any}/key"), Some(json!({"key": "made-up-key-123"}))),
        ("PATCH", format!("/v1/admin/keys/{any}"), Some(json!({"label": "y"}))),
        ("POST", format!("/v1/admin/keys/{any}/balance"), None),
    ];
    let send = |method: &'static str, path: String, token: Option<String>, body: Option<Value>| {
        let t = &t;
        async move {
            match body {
                Some(b) => t.send_json(method, &path, token.as_deref(), b).await,
                None => t.call(method, &path, token.as_deref()).await,
            }
        }
    };
    for (method, path, body) in &routes {
        let (s, e) = send(method, path.clone(), None, body.clone()).await;
        assert_eq!((s, code(&e)), (StatusCode::UNAUTHORIZED, "unauthorized"), "{method} {path} without a token");
        // an editor is refused before anything in the body is looked at, also a body that is no JSON at all
        let (s, e) = send(method, path.clone(), Some(ed.token.clone()), body.clone()).await;
        assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"), "{method} {path} as an editor: {e}");
        if body.is_some() {
            let (s, e) = t.send_raw(method, path, Some(&ed.token), b"not json".to_vec()).await;
            assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"), "{method} {path} as an editor with a bad body: {e}");
        }
    }
    // managers and admins get through the role check (the reads answer; the rest answer about their body or id)
    for token in [&boss.token, &root.token] {
        for (method, path, body) in &routes {
            let (s, e) = send(method, path.clone(), Some(token.clone()), body.clone()).await;
            assert!(s != StatusCode::FORBIDDEN && s != StatusCode::UNAUTHORIZED, "{method} {path}: {s} {e}");
        }
        assert_eq!(t.get(Some(token), "/v1/admin/people").await.0, StatusCode::OK);
        assert_eq!(t.get(Some(token), "/v1/admin/keys").await.0, StatusCode::OK);
    }
}

#[tokio::test]
async fn a_manager_renames_a_person_and_puts_them_on_a_key() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let ann = t.editor("ann").await;
    let cfg = (*t.state.cfg).clone();
    let main = admin::add_provider(&t.db, &cfg, "revana", "Revana main", "https://api.revana.example", "rv-key-00000001", &json!({})).await.unwrap();
    let path = format!("/v1/admin/people/{}", ann.id);

    let (s, p) = t.patch(Some(&boss.token), &path, json!({"name": "  Ann Lee  "})).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!((p["id"].as_str(), p["name"].as_str(), p["key_id"].clone(), p["role"].as_str()), (Some(ann.id.to_string().as_str()), Some("Ann Lee"), Value::Null, Some("editor")));
    assert_eq!(t.get(Some(&ann.token), "/v1/me").await.1["name"], "Ann Lee");
    let (s, p) = t.patch(Some(&boss.token), &path, json!({"key_id": main.to_string()})).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!((p["key_id"].as_str(), p["key_label"].as_str()), (Some(main.to_string().as_str()), Some("Revana main")));
    let stored: Option<Uuid> = sqlx::query_scalar("SELECT provider_account_id FROM users WHERE id = $1").bind(ann.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(stored, Some(main));
    // null: back on the team default
    let (s, p) = t.patch(Some(&boss.token), &path, json!({"key_id": null})).await;
    assert_eq!((s, p["key_id"].clone(), p["key_label"].clone()), (StatusCode::OK, Value::Null, Value::Null));
    // nothing given: nothing changes
    let (s, same) = t.patch(Some(&boss.token), &path, json!({})).await;
    assert_eq!((s, same["name"].as_str()), (StatusCode::OK, Some("Ann Lee")));

    // refusals change nothing
    for (body, status, want) in [
        (json!({"key_id": Uuid::new_v4().to_string()}), StatusCode::NOT_FOUND, "no_such_key"),
        (json!({"key_id": "not-a-key"}), StatusCode::NOT_FOUND, "no_such_key"),
        (json!({"name": "   "}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "x".repeat(81)}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "two\nlines"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": 7}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"disabled": "yes"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
        (json!({"role": "boss"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_role"),
        (json!(["not", "an", "object"]), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
    ] {
        let (s, e) = t.patch(Some(&boss.token), &path, body.clone()).await;
        assert_eq!((s, code(&e)), (status, want), "{body}: {e}");
        assert!(e["error"]["message"].as_str().is_some_and(|m| m.ends_with('.')), "one plain sentence: {e}");
    }
    let (s, e) = t.send_raw("PATCH", &path, Some(&boss.token), b"{\"name\":".to_vec()).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_request"), "{e}");
    for missing in [format!("/v1/admin/people/{}", Uuid::new_v4()), "/v1/admin/people/nobody".to_string()] {
        let (s, e) = t.patch(Some(&boss.token), &missing, json!({"name": "X"})).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"), "{missing}: {e}");
    }
    // 80 characters is fine
    let long = "y".repeat(80);
    assert_eq!(t.patch(Some(&boss.token), &path, json!({"name": long})).await.1["name"].as_str(), Some(long.as_str()));

    // every change is in the audit, under the manager who made it
    let renamed = audits(&t, "person_renamed").await;
    assert_eq!(
        renamed,
        [
            (Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "from": "ann", "to": "Ann Lee"})),
            (Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "from": "Ann Lee", "to": long})),
        ]
    );
    let keyed = audits(&t, "person_key_set").await;
    assert_eq!(
        keyed,
        [
            (Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "key": main.to_string(), "label": "Revana main"})),
            (Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "key": null, "label": null})),
        ]
    );
    // a manager's agent token may do it too, and the row says so
    let (s, made) = t.post(Some(&boss.token), "/v1/agent-tokens", json!({"name": "claude"})).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let (s, _) = t.patch(Some(made["token"].as_str().unwrap()), &path, json!({"name": "Ann"})).await;
    assert_eq!(s, StatusCode::OK);
    let last = audits(&t, "person_renamed").await.pop().unwrap();
    assert_eq!((last.0, last.1.as_str(), last.3["agent_token"].as_str()), (Some(boss.id), "agent", made["short"].as_str()));
}

#[tokio::test]
async fn switching_a_person_off_is_the_user_disable_command_and_nobody_switches_themselves_off() {
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let boss = t.user("boss", Role::Manager).await;
    let deputy = t.user("deputy", Role::Manager).await;
    let ann = t.editor("ann").await;
    let p = t.project(&ann, "Drops").await;
    let (s, g) = t.submit(&ann, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let waiting = g["id"].as_str().unwrap().to_string();
    let (s, made) = t.post(Some(&ann.token), "/v1/agent-tokens", json!({"name": "claude"})).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let agent = made["token"].as_str().unwrap().to_string();

    let (s, v) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", ann.id), json!({"disabled": true})).await;
    assert_eq!((s, v["disabled"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
    // what `takes-server user disable` does: the sign-ins end, the unsent request is cancelled and its hold released
    assert_eq!(t.get(Some(&ann.token), "/v1/me").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(t.get(Some(&agent), "/v1/me").await.0, StatusCode::UNAUTHORIZED);
    let row = t.row(&waiting).await;
    assert_eq!((row["state"].as_i64(), row["error_code"].as_str()), (Some(4), Some("cancelled")), "{row}");
    let kinds: Vec<(String, Value)> =
        sqlx::query_as("SELECT kind, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id").bind(&waiting).fetch_all(&t.db).await.unwrap();
    assert_eq!(kinds, [("hold".to_string(), json!({})), ("release".to_string(), json!({"why": "cancelled"}))]);
    assert_eq!(fake.submits(), 0);
    assert_eq!(
        audits(&t, "user_disabled").await,
        [(Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "sessions": 1, "agent_tokens": 1, "cancelled": 1}))]
    );
    // on again: only the flag (they sign in again; the cancelled request stays cancelled)
    let (s, v) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", ann.id), json!({"disabled": false})).await;
    assert_eq!((s, v["disabled"].as_bool()), (StatusCode::OK, Some(false)), "{v}");
    assert_eq!(audits(&t, "user_enabled").await, [(Some(boss.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string()}))]);
    assert_eq!(t.row(&waiting).await["state"].as_i64(), Some(4));
    // asking for what already is changes nothing and writes nothing
    t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", ann.id), json!({"disabled": false})).await;
    assert_eq!(audits(&t, "user_enabled").await.len(), 1);

    // nobody switches themselves off; a manager may switch off another manager
    let (s, e) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", boss.id), json!({"disabled": true})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "not_yourself"), "{e}");
    assert_eq!(t.get(Some(&boss.token), "/v1/me").await.0, StatusCode::OK);
    let (s, v) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", deputy.id), json!({"disabled": true})).await;
    assert_eq!((s, v["disabled"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
    assert_eq!(t.get(Some(&deputy.token), "/v1/me").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn only_an_admin_changes_a_role_and_nobody_changes_an_admin_here() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let root = t.user("root", Role::Admin).await;
    let other = t.user("other", Role::Admin).await;
    let ann = t.editor("ann").await;
    let ann_path = format!("/v1/admin/people/{}", ann.id);

    // a manager cannot change a role; naming the role the person has already is no change
    let (s, e) = t.patch(Some(&boss.token), &ann_path, json!({"role": "manager"})).await;
    assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"), "{e}");
    let (s, v) = t.patch(Some(&boss.token), &ann_path, json!({"role": "editor", "name": "Ann B"})).await;
    assert_eq!((s, v["role"].as_str(), v["name"].as_str()), (StatusCode::OK, Some("editor"), Some("Ann B")), "{v}");
    // an admin can, between editor and manager; the new role counts at the person's next call
    let (s, v) = t.patch(Some(&root.token), &ann_path, json!({"role": "manager"})).await;
    assert_eq!((s, v["role"].as_str()), (StatusCode::OK, Some("manager")), "{v}");
    assert_eq!(t.get(Some(&ann.token), "/v1/admin/people").await.0, StatusCode::OK);
    let (s, e) = t.patch(Some(&root.token), &ann_path, json!({"role": "admin"})).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_role"), "{e}");
    let (s, v) = t.patch(Some(&root.token), &ann_path, json!({"role": "editor"})).await;
    assert_eq!((s, v["role"].as_str()), (StatusCode::OK, Some("editor")), "{v}");
    assert_eq!(t.get(Some(&ann.token), "/v1/admin/people").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        audits(&t, "person_role_set").await,
        [
            (Some(root.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "from": "editor", "to": "manager"})),
            (Some(root.id), "human".to_string(), ann.email.clone(), json!({"user": ann.id.to_string(), "from": "manager", "to": "editor"})),
        ]
    );
    // an admin is changed by nobody here: not by a manager, not by another admin, not even by themselves
    for (token, target) in [(&boss.token, root.id), (&other.token, root.id), (&root.token, root.id), (&root.token, other.id)] {
        for body in [json!({"name": "New"}), json!({"disabled": true}), json!({"role": "editor"}), json!({"key_id": null})] {
            let (s, e) = t.patch(Some(token), &format!("/v1/admin/people/{target}"), body.clone()).await;
            assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"), "{body}: {e}");
        }
    }
    let admins: Vec<(String, bool)> = sqlx::query_as("SELECT name, disabled FROM users WHERE role = 'admin' ORDER BY name").fetch_all(&t.db).await.unwrap();
    assert_eq!(admins, [("other".to_string(), false), ("root".to_string(), false)]);
}

#[tokio::test]
async fn an_editors_own_answers_carry_no_money_provider_or_key() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let ann = t.editor("ann").await;
    let fake = Arc::new(FakeProvider::new());
    let key = t.route_to(fake.clone()).await;
    sqlx::query("UPDATE provider_accounts SET label = 'Revana main' WHERE id = $1").bind(key).execute(&t.db).await.unwrap();
    let (s, _) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", ann.id), json!({"key_id": key.to_string()})).await;
    assert_eq!(s, StatusCode::OK);
    let p = t.project(&ann, "Drops").await;
    let (s, g) = t.submit(&ann, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = g["id"].as_str().unwrap();
    for path in ["/v1/me".to_string(), "/v1/changes?after=0".to_string(), format!("/v1/generations/{id}"), "/v1/models".to_string(), "/v1/status".to_string()] {
        let (s, v) = t.get(Some(&ann.token), &path).await;
        assert_eq!(s, StatusCode::OK, "{path}: {v}");
        for k in all_keys(&v) {
            for bad in FORBIDDEN_KEYS.iter().chain(["usd", "spent", "key_id", "key_label", "account"].iter()) {
                assert!(!k.contains(bad), "{path}: the editor gets the key {k}: {v}");
            }
        }
        let text = v.to_string().to_lowercase();
        for word in ["revana", "kie", "fake-", key.to_string().as_str()] {
            assert!(!text.contains(word), "{path}: the editor can see {word:?}: {text}");
        }
    }
    // and the manager answers stay closed to them
    assert_eq!(t.get(Some(&ann.token), "/v1/admin/people").await.0, StatusCode::FORBIDDEN);
    assert_eq!(t.get(Some(&ann.token), "/v1/admin/keys").await.0, StatusCode::FORBIDDEN);
}
