mod common;

use std::time::Duration;

use common::*;
use sqlx::postgres::PgListener;
use sqlx::PgPool;
use takes_server::Config;
use uuid::Uuid;

async fn insert_user(db: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (email, name, role) VALUES ($1, 'Test', 'editor') RETURNING id")
        .bind(email)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn insert_project(db: &PgPool, user: Uuid, name: &str) -> (Uuid, i64) {
    sqlx::query_as("INSERT INTO projects (name, created_by) VALUES ($1, $2) RETURNING id, seq")
        .bind(name)
        .bind(user)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn insert_generation(db: &PgPool, user: Uuid, project: Uuid) -> (Uuid, i64) {
    sqlx::query_as(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, model, mode, prompt, params,
           width, height, duration_ms, resolution, has_audio, created_at)
         VALUES ('g' || nextval('gen_short_seq'), $1, $2, $3, 'seedance-2.5', 'text', 'a dog', '{}',
           720, 1280, 5000, 0, true, now())
         RETURNING id, seq",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .bind(project)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn seq_of(db: &PgPool, table: &str, id: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT seq FROM {table} WHERE id = $1")))
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn health_answers_without_a_token() {
    let t = app().await;
    assert_eq!(t.get(None, "/v1/health").await, (StatusCode::OK, json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})));
}

#[tokio::test]
async fn an_unknown_route_answers_with_the_error_body() {
    let t = app().await;
    assert_eq!(
        t.get(None, "/v1/nothing-here").await,
        (StatusCode::NOT_FOUND, json!({"error": {"code": "not_found", "message": "That does not exist."}}))
    );
}

#[tokio::test]
async fn every_write_to_a_synced_table_gets_a_higher_seq() {
    let t = app().await;
    let user = insert_user(&t.db, "a@test.local").await;
    let (project, a) = insert_project(&t.db, user, "First").await;
    sqlx::query("UPDATE projects SET name = 'Renamed' WHERE id = $1").bind(project).execute(&t.db).await.unwrap();
    let b = seq_of(&t.db, "projects", project).await;
    let c: i64 = sqlx::query_scalar("INSERT INTO project_members (project_id, user_id) VALUES ($1, $2) RETURNING seq")
        .bind(project)
        .bind(user)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!(a < b && b < c, "a={a} b={b} c={c}");

    // archiving a member is a change a laptop sees; renaming to the same name is not
    let d: i64 = sqlx::query_scalar("UPDATE project_members SET archived = true WHERE project_id = $1 RETURNING seq")
        .bind(project)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!(d > c);
    sqlx::query("UPDATE projects SET name = 'Renamed' WHERE id = $1").bind(project).execute(&t.db).await.unwrap();
    assert_eq!(seq_of(&t.db, "projects", project).await, b);
}

#[tokio::test]
async fn a_second_writer_waits_for_the_first() {
    let t = app().await;
    let user = insert_user(&t.db, "w@test.local").await;

    let mut tx1 = t.db.begin().await.unwrap();
    let (_, s1): (Uuid, i64) = sqlx::query_as("INSERT INTO projects (name, created_by) VALUES ('P1', $1) RETURNING id, seq")
        .bind(user)
        .fetch_one(&mut *tx1)
        .await
        .unwrap();

    let db = t.db.clone();
    let tx2 = tokio::spawn(async move { insert_project(&db, user, "P2").await.1 });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!tx2.is_finished(), "the second writer must wait for the first one's commit");

    tx1.commit().await.unwrap();
    let s2 = tokio::time::timeout(Duration::from_secs(5), tx2).await.expect("the second writer finishes").unwrap();
    assert!(s2 > s1, "s1={s1} s2={s2}");
}

#[tokio::test]
async fn a_lease_update_keeps_the_seq() {
    let t = app().await;
    let user = insert_user(&t.db, "l@test.local").await;
    let (project, _) = insert_project(&t.db, user, "Leases").await;
    let (generation, s0) = insert_generation(&t.db, user, project).await;

    sqlx::query("UPDATE generations SET lease_until = now(), run_after = now(), attempt = 3 WHERE id = $1")
        .bind(generation)
        .execute(&t.db)
        .await
        .unwrap();
    assert_eq!(seq_of(&t.db, "generations", generation).await, s0);

    sqlx::query("UPDATE generations SET progress = 5 WHERE id = $1").bind(generation).execute(&t.db).await.unwrap();
    assert!(seq_of(&t.db, "generations", generation).await > s0);
}

#[tokio::test]
async fn short_ids_start_at_g100() {
    let t = app().await;
    let first: i64 = sqlx::query_scalar("SELECT nextval('gen_short_seq')").fetch_one(&t.db).await.unwrap();
    assert_eq!(first, 1296); // "100" in base 36
}

#[tokio::test]
async fn synced_writes_announce_who_must_pull() {
    let t = app().await;
    let mut listener = PgListener::connect_with(&t.db).await.unwrap();
    listener.listen("takes_changes").await.unwrap();
    let user = insert_user(&t.db, "n@test.local").await;

    let (project, _) = insert_project(&t.db, user, "Notify").await;
    let n = tokio::time::timeout(Duration::from_secs(5), listener.recv()).await.unwrap().unwrap();
    assert_eq!(n.payload(), "*");

    insert_generation(&t.db, user, project).await;
    let n = tokio::time::timeout(Duration::from_secs(5), listener.recv()).await.unwrap().unwrap();
    assert_eq!(n.payload(), user.to_string());
}

#[tokio::test]
async fn the_audit_log_cannot_be_changed() {
    let t = app().await;
    sqlx::query("INSERT INTO audit_log (action, subject) VALUES ('test', 'x')").execute(&t.db).await.unwrap();
    for sql in ["UPDATE audit_log SET action = 'changed'", "DELETE FROM audit_log", "TRUNCATE audit_log"] {
        let err = sqlx::query(sql).execute(&t.db).await.expect_err(sql).to_string();
        assert!(err.contains("append-only"), "{sql}: {err}");
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'test'").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn outputs_hold_several_rows_and_the_last_frame() {
    let t = app().await;
    let user = insert_user(&t.db, "o@test.local").await;
    let (project, _) = insert_project(&t.db, user, "Outputs").await;
    let (generation, _) = insert_generation(&t.db, user, project).await;
    for (kind, ord) in [("original", 0), ("last_frame", 0), ("last_frame", 1), ("poster", 0)] {
        sqlx::query("INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes) VALUES ($1, $2, $3, '\\x00', 'p', 1)")
            .bind(generation)
            .bind(kind)
            .bind(ord)
            .execute(&t.db)
            .await
            .unwrap();
    }
    let bad = sqlx::query("INSERT INTO outputs (generation_id, kind, hash, path, bytes) VALUES ($1, 'thumbnail', '\\x00', 'p', 1)")
        .bind(generation)
        .execute(&t.db)
        .await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn a_model_routes_to_an_ordered_list_of_accounts() {
    let t = app().await;
    let mut accounts = Vec::new();
    for label in ["first", "second"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO provider_accounts (provider, label, base_url, key_enc, key_last4, options)
             VALUES ('standin', $1, 'http://127.0.0.1:8788', '\\x00', 'abcd', '{\"upload_host\": \"x\"}') RETURNING id",
        )
        .bind(label)
        .fetch_one(&t.db)
        .await
        .unwrap();
        accounts.push(id);
    }
    for (priority, id) in [(1, accounts[1]), (0, accounts[0])] {
        sqlx::query("INSERT INTO model_policy (model, provider_account_id, priority) VALUES ('seedance-2.5', $1, $2)")
            .bind(id)
            .bind(priority)
            .execute(&t.db)
            .await
            .unwrap();
    }
    let order: Vec<Uuid> =
        sqlx::query_scalar("SELECT provider_account_id FROM model_policy WHERE model = 'seedance-2.5' ORDER BY priority")
            .fetch_all(&t.db)
            .await
            .unwrap();
    assert_eq!(order, accounts);
    let options: serde_json::Value = sqlx::query_scalar("SELECT options FROM provider_accounts WHERE label = 'first'")
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert_eq!(options, json!({"upload_host": "x"}));
}

#[tokio::test]
async fn the_server_restarts_on_the_same_database_and_port() {
    let mut t = app().await;
    let base = t.base.clone();
    insert_user(&t.db, "r@test.local").await;

    t.stop_server().await;
    assert!(t.http.get(format!("{base}/v1/health")).send().await.is_err(), "nothing answers while stopped");

    t.start_server().await;
    assert_eq!(t.base, base);
    assert_eq!(t.get(None, "/v1/health").await.0, StatusCode::OK);
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(&t.state.db).await.unwrap();
    assert_eq!(users, 1);
}

#[tokio::test]
#[should_panic(expected = "Postgres is not running. Start it with: node tools/pg/pg.mjs up")]
async fn no_postgres_fails_with_the_start_sentence() {
    test_db_at("postgres://nobody:nothing@127.0.0.1:1/postgres").await;
}

#[test]
fn config_needs_the_database_the_media_folder_and_the_master_key() {
    assert!(Config::from_env(&|_| None).unwrap_err().contains("TAKES_DATABASE_URL"));

    let key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="; // bytes 0..32
    let env = |name: &str| match name {
        "TAKES_DATABASE_URL" => Some("postgres://u@127.0.0.1/db".to_string()),
        "TAKES_MEDIA_DIR" => Some("D:\\media dir".to_string()),
        "TAKES_MASTER_KEY" => Some(key.to_string()),
        _ => None,
    };
    let cfg = Config::from_env(&env).unwrap();
    assert_eq!(cfg.listen, "127.0.0.1:8787".parse().unwrap());
    assert_eq!(cfg.public_url, "http://127.0.0.1:8787");
    assert_eq!(cfg.workers, 8);
    assert_eq!(cfg.poll_every, Duration::from_secs(3));
    assert_eq!(cfg.job_timeout, Duration::from_secs(30 * 60));
    assert_eq!(cfg.lease, Duration::from_secs(120));
    assert_eq!(cfg.max_attempts, 8);
    assert_eq!(cfg.max_active_per_user, 500);
    assert_eq!(cfg.session_days, 30);
    assert_eq!(cfg.ffmpeg, "ffmpeg");
    assert!(!cfg.dev);
    assert_eq!(cfg.master_key, std::array::from_fn::<u8, 32, _>(|i| i as u8));
    assert!(!format!("{cfg:?}").contains(key), "the master key never reaches a log");

    for (name, value, needle) in [
        ("TAKES_MEDIA_DIR", None, "TAKES_MEDIA_DIR"),
        ("TAKES_MASTER_KEY", None, "TAKES_MASTER_KEY"),
        ("TAKES_MASTER_KEY", Some("c2hvcnQ="), "32 bytes"),
        ("TAKES_LISTEN", Some("not an address"), "TAKES_LISTEN"),
        ("TAKES_WORKERS", Some("many"), "TAKES_WORKERS"),
    ] {
        let err = Config::from_env(&|n: &str| if n == name { value.map(str::to_string) } else { env(n) }).unwrap_err();
        assert!(err.contains(needle), "{name}: {err}");
    }
    let dev = Config::from_env(&|n: &str| if n == "TAKES_DEV" { Some("1".to_string()) } else { env(n) }).unwrap();
    assert!(dev.dev);
}

#[test]
fn the_job_time_out_can_be_set_in_seconds() {
    let key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    let env = |value: Option<&'static str>| {
        move |name: &str| match name {
            "TAKES_DATABASE_URL" => Some("postgres://u@127.0.0.1/db".to_string()),
            "TAKES_MEDIA_DIR" => Some("m".to_string()),
            "TAKES_MASTER_KEY" => Some(key.to_string()),
            "TAKES_JOB_TIMEOUT_SECS" => value.map(str::to_string),
            _ => None,
        }
    };
    // unset or empty: 30 minutes, as before
    assert_eq!(Config::from_env(&env(None)).unwrap().job_timeout, Duration::from_secs(30 * 60));
    assert_eq!(Config::from_env(&env(Some(" "))).unwrap().job_timeout, Duration::from_secs(30 * 60));
    // the phase 3b walk-through stops a #timeout job after 20 s
    assert_eq!(Config::from_env(&env(Some("20"))).unwrap().job_timeout, Duration::from_secs(20));
    for bad in ["0", "-5", "1.5", "soon"] {
        let e = Config::from_env(&env(Some(bad))).unwrap_err();
        assert!(e.contains("TAKES_JOB_TIMEOUT_SECS"), "{bad}: {e}");
    }
}

#[test]
fn tests_run_on_fast_worker_settings() {
    let cfg = Config::for_tests("postgres://x".to_string(), "C:\\m".into());
    assert_eq!(cfg.listen.port(), 0);
    assert_eq!(cfg.poll_every, Duration::from_millis(50));
    assert_eq!(cfg.idle_every, Duration::from_millis(50));
    assert_eq!(cfg.lease, Duration::from_secs(2));
    assert_eq!(cfg.job_timeout, Duration::from_secs(5));
    assert_eq!(cfg.workers, 2);
}

#[tokio::test]
async fn a_generation_state_above_7_is_refused() {
    let app = app().await;
    let user = insert_user(&app.db, "state@x.co").await;
    let project = insert_project(&app.db, user, "p").await.0;
    let (id, _) = insert_generation(&app.db, user, project).await;
    for ok in 0..=7i16 {
        sqlx::query("UPDATE generations SET state = $1 WHERE id = $2").bind(ok).bind(id).execute(&app.db).await.unwrap();
    }
    for bad in [8i16, -1] {
        assert!(sqlx::query("UPDATE generations SET state = $1 WHERE id = $2").bind(bad).bind(id).execute(&app.db).await.is_err(), "{bad}");
    }
}

#[tokio::test]
async fn the_tables_are_the_3a_ones_and_the_ledger_ones() {
    let t = app().await;
    let tables: Vec<String> =
        sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations' ORDER BY 1")
            .fetch_all(&t.db)
            .await
            .unwrap();
    let mut want = vec![
        "audit_log", "generation_refs", "generations", "invites", "login_failures", "model_policy", "outputs", "price_table", "project_members",
        "projects", "provider_accounts", "ref_files", "ref_uploads", "sessions", "users",
        // phase 3b
        "budgets", "login_ip_failures", "provider_balance_snapshots", "provider_uploads", "usage_ledger",
        // phase 4 (the Drive archive)
        "archive_jobs", "drive_accounts", "drive_daily_bytes", "drive_folders", "drive_projects", "drive_refs",
        // phase 5 (the command line)
        "agent_tokens", "batches",
    ];
    want.sort_unstable();
    assert_eq!(tables, want);

    let columns = |table: &'static str| {
        let db = t.db.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT column_name::text FROM information_schema.columns WHERE table_name = $1").bind(table).fetch_all(&db).await.unwrap()
        }
    };
    let generations = columns("generations").await;
    for c in ["held_usd", "received_at"] {
        assert!(generations.iter().any(|g| g == c), "generations has {c}");
    }
    let accounts = columns("provider_accounts").await;
    for c in ["rev", "last_fault", "last_fault_at"] {
        assert!(accounts.iter().any(|a| a == c), "provider_accounts has {c}");
    }
    assert!(columns("price_table").await.iter().any(|c| c == "video_input"));
}

#[tokio::test]
async fn generation_views_never_read_held_usd() {
    let t = app().await;
    let u = t.editor("held").await;
    let project: Uuid = t.project(&u, "Held").await.parse().unwrap();
    let (generation, s0) = insert_generation(&t.db, u.id, project).await;
    let received: bool = sqlx::query_scalar("SELECT received_at IS NOT NULL FROM generations WHERE id = $1").bind(generation).fetch_one(&t.db).await.unwrap();
    assert!(received, "received_at is filled in by the server");

    // a hold placed or closed is not a change a laptop sees
    sqlx::query("UPDATE generations SET held_usd = 0.4567 WHERE id = $1").bind(generation).execute(&t.db).await.unwrap();
    assert_eq!(seq_of(&t.db, "generations", generation).await, s0);

    let (status, body) = t.get(Some(&u.token), "/v1/changes?after=0").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = body.to_string();
    assert!(text.contains(&generation.to_string()), "the generation is in the changes: {text}");
    assert!(!text.contains("held") && !text.contains("0.4567"), "{text}");
    for key in takes_core::wire::all_keys(&body) {
        for bad in takes_core::wire::FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}");
        }
    }
}
