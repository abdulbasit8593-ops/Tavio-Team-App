mod common;

use std::collections::HashMap;

use common::*;
use sqlx::PgPool;
use takes_server::admin;
use takes_server::ledger::{self, billed_seconds, estimate_usd, round_up_usd, HoldFor, JobFacts, Price, LEDGER_LOCK_CLASS};
use uuid::Uuid;

async fn insert_user(db: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (email, name, role) VALUES ($1, 'Test', 'editor') RETURNING id").bind(email).fetch_one(db).await.unwrap()
}

async fn insert_project(db: &PgPool, user: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ('Ledger', $1) RETURNING id").bind(user).fetch_one(db).await.unwrap()
}

async fn insert_generation(db: &PgPool, user: Uuid, project: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, model, mode, prompt, params,
           width, height, duration_ms, resolution, has_audio, created_at)
         VALUES ('g' || nextval('gen_short_seq'), $1, $2, $3, 'seedance-2.5', 'text', 'a dog', '{}', 720, 1280, 5000, 0, true, now())
         RETURNING id",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .bind(project)
    .fetch_one(db)
    .await
    .unwrap()
}

/// A person, their project and one generation in it.
async fn one_generation(db: &PgPool) -> (Uuid, Uuid, Uuid) {
    let user = insert_user(db, &format!("{}@test.local", Uuid::new_v4().simple())).await;
    let project = insert_project(db, user).await;
    (user, project, insert_generation(db, user, project).await)
}

fn db_code(e: &sqlx::Error) -> String {
    match e {
        sqlx::Error::Database(d) => d.code().map(|c| c.to_string()).unwrap_or_default(),
        other => format!("not a database error: {other}"),
    }
}

const UNIQUE: &str = "23505";
const CHECK: &str = "23514";

#[tokio::test]
async fn the_ledger_is_append_only_and_a_hold_closes_once() {
    let t = app().await;
    let (user, project, generation) = one_generation(&t.db).await;
    let hold: i64 = sqlx::query_scalar(
        "INSERT INTO usage_ledger (kind, generation_id, user_id, project_id, provider, model, amount_usd)
         VALUES ('hold', $1, $2, $3, 'revana', 'seedance-2.5', 0.36) RETURNING id",
    )
    .bind(generation)
    .bind(user)
    .bind(project)
    .fetch_one(&t.db)
    .await
    .unwrap();

    for sql in ["UPDATE usage_ledger SET amount_usd = 0", "DELETE FROM usage_ledger", "TRUNCATE usage_ledger"] {
        let err = sqlx::query(sql).execute(&t.db).await.expect_err(sql).to_string();
        assert!(err.contains("usage_ledger is append-only"), "{sql}: {err}");
    }

    let close = |kind: &'static str, hold_id: Option<i64>, amount: f64| {
        let db = t.db.clone();
        async move {
            sqlx::query("INSERT INTO usage_ledger (kind, hold_id, generation_id, amount_usd) VALUES ($1, $2, $3, $4::float8::numeric)")
                .bind(kind)
                .bind(hold_id)
                .bind(generation)
                .bind(amount)
                .execute(&db)
                .await
        }
    };
    close("release", Some(hold), 0.36).await.expect("the first release");
    assert_eq!(db_code(&close("release", Some(hold), 0.36).await.expect_err("a second release")), UNIQUE);
    close("settle", Some(hold), 0.31).await.expect("the first settle");
    assert_eq!(db_code(&close("settle", Some(hold), 0.31).await.expect_err("a second settle")), UNIQUE);

    assert_eq!(db_code(&close("release", None, 0.36).await.expect_err("a release without its hold")), CHECK);
    assert_eq!(db_code(&close("settle", None, 0.36).await.expect_err("a settle without its hold")), CHECK);
    assert_eq!(db_code(&close("hold", Some(hold), 0.36).await.expect_err("a hold that names a hold")), CHECK);
    assert_eq!(db_code(&close("hold", None, -1.0).await.expect_err("a negative amount")), CHECK);
    assert_eq!(db_code(&close("refund", None, 1.0).await.expect_err("an unknown kind")), CHECK);
    // a drift row is a kind of its own and closes nothing
    close("drift", None, 0.0).await.expect("a drift row");

    let rows: Vec<(String, Option<i64>, f64)> =
        sqlx::query_as("SELECT kind, hold_id, amount_usd::float8 FROM usage_ledger ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(
        rows,
        [("hold".to_string(), None, 0.36), ("release".to_string(), Some(hold), 0.36), ("settle".to_string(), Some(hold), 0.31), ("drift".to_string(), None, 0.0)]
    );
}

async fn price_row(db: &PgPool, provider: &str) -> (Value, Value) {
    sqlx::query_as("SELECT usd_per_second, video_input FROM price_table WHERE provider = $1 AND model = 'seedance-2.5'").bind(provider).fetch_one(db).await.unwrap()
}

#[tokio::test]
async fn prices_are_per_resolution_for_input_video() {
    let t = app().await;
    admin::set_price(&t.db, "revana", "seedance-2.5", &[("480p", 0.09), ("720p", 0.21)], &[("480p", 0.06), ("720p", 0.15)]).await.unwrap();
    assert_eq!(price_row(&t.db, "revana").await, (json!({"480p": 0.09, "720p": 0.21}), json!({"480p": 0.06, "720p": 0.15})));

    // input-video prices name every resolution of the model or none, and each is above zero
    let per_second = [("480p", 0.14), ("720p", 0.315)];
    for bad in [
        vec![("480p", 0.085)],
        vec![("480p", 0.085), ("720p", 0.19), ("1080p", 0.3)],
        vec![("480p", 0.085), ("1080p", 0.19)],
        vec![("480p", 0.085), ("720p", 0.0)],
        vec![("480p", 0.085), ("720p", -0.19)],
        vec![("480p", 0.085), ("720p", f64::NAN)],
    ] {
        let e = admin::set_price(&t.db, "kie", "seedance-2.5", &per_second, &bad).await.expect_err(&format!("{bad:?}"));
        assert_eq!((e.status, e.code), (StatusCode::UNPROCESSABLE_ENTITY, "bad_price"), "{bad:?}");
    }
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM price_table WHERE provider = 'kie'").fetch_one(&t.db).await.unwrap();
    assert_eq!(none, 0, "a refused price writes nothing");

    // no input-video prices at all is allowed (the ledger then uses the output rate)
    admin::set_price(&t.db, "kie", "seedance-2.5", &per_second, &[]).await.unwrap();
    assert_eq!(price_row(&t.db, "kie").await, (json!({"480p": 0.14, "720p": 0.315}), json!({})));
    // setting it again replaces both maps
    admin::set_price(&t.db, "kie", "seedance-2.5", &per_second, &[("480p", 0.085), ("720p", 0.19)]).await.unwrap();
    assert_eq!(price_row(&t.db, "kie").await.1, json!({"480p": 0.085, "720p": 0.19}));

    let audits: Vec<(String, Value)> =
        sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'price_set' ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(
        audits,
        [
            ("revana/seedance-2.5".to_string(), json!({"usd_per_second": {"480p": 0.09, "720p": 0.21}, "video_input": {"480p": 0.06, "720p": 0.15}})),
            ("kie/seedance-2.5".to_string(), json!({"usd_per_second": {"480p": 0.14, "720p": 0.315}, "video_input": {}})),
            ("kie/seedance-2.5".to_string(), json!({"usd_per_second": {"480p": 0.14, "720p": 0.315}, "video_input": {"480p": 0.085, "720p": 0.19}})),
        ]
    );
}

#[tokio::test]
async fn a_database_migrated_from_0003_keeps_its_input_video_price_per_resolution() {
    let (db, url) = test_db_until(3).await;
    let has_column: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'price_table' AND column_name = 'video_input')")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!has_column, "the helper stops before 0004");
    for (provider, video_input) in [("revana", 0.03), ("kie", 0.0)] {
        sqlx::query(
            "INSERT INTO price_table (provider, model, usd_per_second, video_input_usd_per_second)
             VALUES ($1, 'seedance-2.5', '{\"480p\": 0.05, \"720p\": 0.1}', $2::float8::numeric)",
        )
        .bind(provider)
        .bind(video_input)
        .execute(&db)
        .await
        .unwrap();
    }
    // a row without output prices but with an input-video figure must not stop the migration
    sqlx::query(
        "INSERT INTO price_table (provider, model, usd_per_second, video_input_usd_per_second)
         VALUES ('bare', 'seedance-2.5', '{}', 0.04)",
    )
    .execute(&db)
    .await
    .unwrap();
    db.close().await;

    let db = takes_server::connect(&url).await.expect("the rest of the migrations run");
    let revana = price_row(&db, "revana").await;
    let kie = price_row(&db, "kie").await;
    let bare = price_row(&db, "bare").await;
    db.close().await;
    assert_eq!(bare, (json!({}), json!({})), "an empty price row keeps an empty input-video map");
    drop_db(&url).await;
    assert_eq!(revana, (json!({"480p": 0.05, "720p": 0.1}), json!({"480p": 0.03, "720p": 0.03})));
    assert_eq!(kie, (json!({"480p": 0.05, "720p": 0.1}), json!({})), "no input-video figure: no input-video prices");
}

#[tokio::test]
async fn budgets_hold_one_row_per_scope_person_and_period() {
    let t = app().await;
    let u = insert_user(&t.db, "budget@test.local").await;
    let add = |scope: &'static str, user: Option<Uuid>, period: &'static str, usd: f64| {
        let db = t.db.clone();
        async move {
            sqlx::query("INSERT INTO budgets (scope, user_id, period, limit_usd) VALUES ($1, $2, $3, $4::float8::numeric)")
                .bind(scope)
                .bind(user)
                .bind(period)
                .bind(usd)
                .execute(&db)
                .await
        }
    };
    add("team", None, "day", 150.0).await.expect("the team's day limit");
    assert_eq!(db_code(&add("team", None, "day", 100.0).await.expect_err("a second team day limit")), UNIQUE);
    add("team", None, "month", 3000.0).await.expect("the team's month limit");
    add("user", None, "day", 25.0).await.expect("the default day limit for everyone");
    assert_eq!(db_code(&add("user", None, "day", 20.0).await.expect_err("a second default")), UNIQUE);
    add("user", Some(u), "day", 40.0).await.expect("one person's own day limit");
    assert_eq!(db_code(&add("user", Some(u), "day", 30.0).await.expect_err("a second own limit")), UNIQUE);
    assert_eq!(db_code(&add("team", Some(u), "day", 10.0).await.expect_err("a team row naming a person")), CHECK);
    assert_eq!(db_code(&add("project", None, "day", 10.0).await.expect_err("an unknown scope")), CHECK);
    assert_eq!(db_code(&add("user", Some(u), "week", 10.0).await.expect_err("an unknown period")), CHECK);
    assert_eq!(db_code(&add("user", Some(u), "month", -1.0).await.expect_err("a negative limit")), CHECK);

    let rows: Vec<(String, Option<Uuid>, String, f64, bool)> =
        sqlx::query_as("SELECT scope, user_id, period, limit_usd::float8, enabled FROM budgets ORDER BY scope, user_id NULLS FIRST, period").fetch_all(&t.db).await.unwrap();
    assert_eq!(
        rows,
        [
            ("team".to_string(), None, "day".to_string(), 150.0, true),
            ("team".to_string(), None, "month".to_string(), 3000.0, true),
            ("user".to_string(), None, "day".to_string(), 25.0, true),
            ("user".to_string(), Some(u), "day".to_string(), 40.0, true),
        ]
    );
}

#[tokio::test]
async fn uploads_snapshots_and_address_failures_have_their_keys() {
    let t = app().await;
    let user = insert_user(&t.db, "up@test.local").await;
    let account: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_accounts (provider, label, base_url, key_enc, key_last4) VALUES ('revana', 'a', 'http://127.0.0.1:9', '\\x00', 'abcd') RETURNING id",
    )
    .fetch_one(&t.db)
    .await
    .unwrap();
    let (rev, fault): (i32, Option<String>) = sqlx::query_as("SELECT rev, last_fault FROM provider_accounts WHERE id = $1").bind(account).fetch_one(&t.db).await.unwrap();
    assert_eq!((rev, fault), (0, None));
    let reference: Uuid =
        sqlx::query_scalar("INSERT INTO ref_files (hash, kind, ext, bytes, created_by) VALUES ('\\x01', 'image', 'png', 10, $1) RETURNING id").bind(user).fetch_one(&t.db).await.unwrap();
    let upload = |url: &'static str| {
        let db = t.db.clone();
        async move {
            sqlx::query("INSERT INTO provider_uploads (provider_account_id, ref_id, url, expires_at) VALUES ($1, $2, $3, now() + interval '20 hours')")
                .bind(account)
                .bind(reference)
                .bind(url)
                .execute(&db)
                .await
        }
    };
    upload("https://files.example/a").await.expect("the first upload");
    assert_eq!(db_code(&upload("https://files.example/b").await.expect_err("a second upload of the same file to the same account")), UNIQUE);

    sqlx::query("INSERT INTO provider_balance_snapshots (provider_account_id, balance_usd) VALUES ($1, 12.345678)").bind(account).execute(&t.db).await.unwrap();
    let balance: f64 = sqlx::query_scalar("SELECT balance_usd::float8 FROM provider_balance_snapshots").fetch_one(&t.db).await.unwrap();
    assert_eq!(balance, 12.345678);

    sqlx::query("INSERT INTO login_ip_failures (ip, failures) VALUES ('203.0.113.7', 1)").execute(&t.db).await.unwrap();
    let again = sqlx::query("INSERT INTO login_ip_failures (ip) VALUES ('203.0.113.7')").execute(&t.db).await.expect_err("one row per address");
    assert_eq!(db_code(&again), UNIQUE);
}

// ---- Task 6: estimates, holds, settles and releases ----

fn rates(items: &[(&str, f64)]) -> HashMap<String, f64> {
    items.iter().map(|(r, v)| (r.to_string(), *v)).collect()
}

/// Revana's list prices (design section 6).
fn list() -> Price {
    Price { per_second: rates(&[("480p", 0.09), ("720p", 0.21)]), video_input: rates(&[("480p", 0.06), ("720p", 0.15)]) }
}

/// Kie's list prices (design section 6).
fn kie_list() -> Price {
    Price { per_second: rates(&[("480p", 0.14), ("720p", 0.315)]), video_input: rates(&[("480p", 0.085), ("720p", 0.19)]) }
}

fn facts<'a>(mode: &'a str, resolution: &'a str, duration_s: Option<u32>, input_video_ms: u64) -> JobFacts<'a> {
    JobFacts { mode, resolution, duration_s, input_video_ms }
}

#[test]
fn estimates_at_list_prices() {
    let f = facts;
    assert_eq!(estimate_usd(&list(), &f("text", "480p", Some(4), 0), 5, 1.0), Ok(0.36));
    assert_eq!(estimate_usd(&list(), &f("text", "720p", Some(10), 0), 5, 1.0), Ok(2.10));
    assert_eq!(estimate_usd(&list(), &f("text", "480p", None, 0), 5, 1.0), Ok(0.45)); // auto on Revana
    assert_eq!(estimate_usd(&list(), &f("text", "480p", None, 0), 30, 1.0), Ok(2.70)); // auto on Kie
    assert_eq!(estimate_usd(&list(), &f("refs", "480p", Some(6), 9_200), 5, 1.0), Ok(0.96)); // (6 + 10) x 0.06
    assert_eq!(estimate_usd(&list(), &f("edit", "720p", None, 8_000), 5, 1.0), Ok(2.40)); // (8 + 8) x 0.15
    assert_eq!(estimate_usd(&list(), &f("text", "480p", Some(4), 0), 5, 1.45), Ok(0.522));
    assert!(estimate_usd(&list(), &f("text", "1080p", Some(4), 0), 5, 1.0).is_err());

    // the plan's other figures: a 5 s 480p hold with Revana's 1.45 margin, and Kie's 4 s and 5 s holds at 480p
    assert_eq!(estimate_usd(&list(), &f("text", "480p", Some(5), 0), 5, 1.45), Ok(0.6525));
    assert_eq!(estimate_usd(&kie_list(), &f("text", "480p", Some(4), 0), 30, 1.0), Ok(0.56));
    assert_eq!(estimate_usd(&kie_list(), &f("text", "480p", Some(5), 0), 30, 1.0), Ok(0.70));
    assert_eq!(estimate_usd(&kie_list(), &f("refs", "720p", Some(4), 2_000), 30, 1.0), Ok(1.14)); // (4 + 2) x 0.19
}

#[test]
fn billed_seconds_are_output_plus_input_video_rounded_up() {
    assert_eq!(billed_seconds(&facts("text", "480p", Some(4), 0), 5), 4);
    assert_eq!(billed_seconds(&facts("text", "480p", None, 0), 5), 5);
    assert_eq!(billed_seconds(&facts("text", "480p", None, 0), 30), 30);
    assert_eq!(billed_seconds(&facts("refs", "480p", Some(6), 9_200), 5), 16);
    assert_eq!(billed_seconds(&facts("refs", "480p", Some(6), 1), 5), 7);
    assert_eq!(billed_seconds(&facts("refs", "480p", Some(6), 9_000), 5), 15);
    // an edit's output is as long as its source, whatever duration was asked for
    assert_eq!(billed_seconds(&facts("edit", "720p", None, 8_000), 5), 16);
    assert_eq!(billed_seconds(&facts("edit", "720p", Some(4), 8_001), 5), 18);
}

#[test]
fn amounts_round_up_to_four_decimals_and_a_float_hair_is_no_extra_cent() {
    // 3 x 0.19 is a hair above 0.57 in binary, and 0.14 x 10^4 a hair above 1400: a plain ceiling would bill an extra
    // ten-thousandth; both stay exact
    assert_ne!(3.0 * 0.19, 0.57);
    assert_eq!(round_up_usd(3.0 * 0.19), 0.57);
    assert_eq!(estimate_usd(&kie_list(), &facts("refs", "720p", Some(1), 2_000), 30, 1.0), Ok(0.57));
    assert_eq!((0.14f64 * 1e4).ceil(), 1401.0);
    assert_eq!(round_up_usd(0.14), 0.14);
    assert_eq!(estimate_usd(&kie_list(), &facts("text", "480p", Some(1), 0), 30, 1.0), Ok(0.14));
    assert_eq!(estimate_usd(&list(), &facts("text", "720p", Some(7), 0), 5, 1.0), Ok(1.47));
    assert_eq!(round_up_usd(0.36 + 2e-10), 0.36);
    assert_eq!(round_up_usd(0.36 - 2e-10), 0.36);
    // past the fourth decimal, it rounds up, never down
    assert_eq!(round_up_usd(0.12341), 0.1235);
    assert_eq!(round_up_usd(0.36 + 1e-6), 0.3601);
    let odd = Price { per_second: rates(&[("480p", 0.033_333)]), video_input: HashMap::new() };
    assert_eq!(estimate_usd(&odd, &facts("text", "480p", Some(5), 0), 5, 1.0), Ok(0.1667)); // 0.166665
    // input video without an input-video price uses the output price
    assert_eq!(estimate_usd(&odd, &facts("refs", "480p", Some(4), 2_000), 5, 1.0), Ok(0.2)); // 6 x 0.033333 = 0.199998
    // a margin that is not a positive number has no estimate
    for margin in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(estimate_usd(&list(), &facts("text", "480p", Some(4), 0), 5, margin).is_err(), "{margin}");
    }
}

/// A person, their project and a provider account; each test makes generations under them.
struct Owner {
    user: Uuid,
    project: Uuid,
    account: Uuid,
}

async fn owner(db: &PgPool) -> Owner {
    let user = insert_user(db, &format!("{}@test.local", Uuid::new_v4().simple())).await;
    let project = insert_project(db, user).await;
    let account: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_accounts (provider, label, base_url, key_enc, key_last4) VALUES ('revana', $1, 'http://127.0.0.1:9', '\\x00', 'abcd') RETURNING id",
    )
    .bind(Uuid::new_v4().simple().to_string())
    .fetch_one(db)
    .await
    .unwrap();
    Owner { user, project, account }
}

async fn place_hold(db: &PgPool, o: &Owner, generation: Uuid, amount: f64) -> i64 {
    let mut tx = db.begin().await.unwrap();
    let h = HoldFor { generation, user: o.user, project: o.project, account: o.account, provider: "revana", model: "seedance-2.5", actor: "human" };
    let id = ledger::hold(&mut tx, &h, amount).await.unwrap();
    tx.commit().await.unwrap();
    id
}

async fn settle(db: &PgPool, generation: Uuid, cost: Option<f64>) -> Option<f64> {
    let mut tx = db.begin().await.unwrap();
    let r = ledger::settle(&mut tx, generation, cost).await.unwrap();
    tx.commit().await.unwrap();
    r
}

async fn release(db: &PgPool, generation: Uuid, why: &str) -> bool {
    let mut tx = db.begin().await.unwrap();
    let r = ledger::release(&mut tx, generation, why).await.unwrap();
    tx.commit().await.unwrap();
    r
}

/// The ledger rows of a generation: kind, the hold it closes, amount, detail.
async fn rows_of(db: &PgPool, generation: Uuid) -> Vec<(String, Option<i64>, f64, Value)> {
    sqlx::query_as("SELECT kind, hold_id, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1 ORDER BY id")
        .bind(generation)
        .fetch_all(db)
        .await
        .unwrap()
}

async fn held(db: &PgPool, generation: Uuid) -> Option<f64> {
    sqlx::query_scalar("SELECT held_usd::float8 FROM generations WHERE id = $1").bind(generation).fetch_one(db).await.unwrap()
}

async fn seq(db: &PgPool, generation: Uuid) -> i64 {
    sqlx::query_scalar("SELECT seq FROM generations WHERE id = $1").bind(generation).fetch_one(db).await.unwrap()
}

fn row(kind: &str, hold: Option<i64>, amount: f64, detail: Value) -> (String, Option<i64>, f64, Value) {
    (kind.to_string(), hold, amount, detail)
}

#[tokio::test]
async fn the_price_is_read_per_provider_and_model() {
    let t = app().await;
    admin::set_price(&t.db, "revana", "seedance-2.5", LIST_PER_SECOND, LIST_VIDEO_INPUT).await.unwrap();
    admin::set_price(&t.db, "kie", "seedance-2.5", &[("480p", 0.14), ("720p", 0.315)], &[]).await.unwrap();
    assert_eq!(ledger::price(&t.db, "revana", "seedance-2.5").await.unwrap(), Some(list()));
    let kie = ledger::price(&t.db, "kie", "seedance-2.5").await.unwrap().expect("kie's price");
    assert_eq!(kie, Price { per_second: rates(&[("480p", 0.14), ("720p", 0.315)]), video_input: HashMap::new() });
    assert_eq!(ledger::price(&t.db, "standin", "seedance-2.5").await.unwrap(), None);
    assert_eq!(ledger::price(&t.db, "revana", "other-model").await.unwrap(), None);
}

#[tokio::test]
async fn hold_then_settle_then_nothing_is_open() {
    let t = app().await;
    let o = owner(&t.db).await;
    let g = insert_generation(&t.db, o.user, o.project).await;
    let s0 = seq(&t.db, g).await;
    assert_eq!(ledger::open_hold(&t.db, g).await.unwrap(), None);

    let id = place_hold(&t.db, &o, g, 0.36).await;
    assert_eq!(rows_of(&t.db, g).await, [row("hold", None, 0.36, json!({}))]);
    let who: (Option<Uuid>, Option<Uuid>, Option<Uuid>, Option<String>, Option<String>, String) =
        sqlx::query_as("SELECT user_id, project_id, provider_account_id, provider, model, actor FROM usage_ledger WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!(who, (Some(o.user), Some(o.project), Some(o.account), Some("revana".into()), Some("seedance-2.5".into()), "human".into()));
    assert_eq!(held(&t.db, g).await, Some(0.36));
    assert_eq!(ledger::open_hold(&t.db, g).await.unwrap(), Some((id, 0.36)));

    assert_eq!(settle(&t.db, g, Some(0.31)).await, Some(0.31));
    let after = [row("hold", None, 0.36, json!({})), row("release", Some(id), 0.36, json!({"why": "settled"})), row("settle", Some(id), 0.31, json!({}))];
    assert_eq!(rows_of(&t.db, g).await, after);
    // the closing rows carry the same person, project, account, provider and model (spend is counted from them)
    let same: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM usage_ledger WHERE generation_id = $1 AND user_id = $2 AND project_id = $3 AND provider_account_id = $4
           AND provider = 'revana' AND model = 'seedance-2.5' AND actor = 'human'",
    )
    .bind(g)
    .bind(o.user)
    .bind(o.project)
    .bind(o.account)
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!(same, 3);
    assert_eq!(held(&t.db, g).await, None);
    assert_eq!(ledger::open_hold(&t.db, g).await.unwrap(), None);

    // both are safe to call again: nothing more is written
    assert_eq!(settle(&t.db, g, Some(0.31)).await, None);
    assert!(!release(&t.db, g, "failed").await);
    assert_eq!(rows_of(&t.db, g).await, after);
    assert_eq!(seq(&t.db, g).await, s0, "a laptop is never told about the ledger");
    let audits: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'settle_over_hold'").fetch_one(&t.db).await.unwrap();
    assert_eq!(audits, 0);
}

#[tokio::test]
async fn a_release_alone_on_failure() {
    let t = app().await;
    let o = owner(&t.db).await;
    let g = insert_generation(&t.db, o.user, o.project).await;
    let id = place_hold(&t.db, &o, g, 0.36).await;
    assert!(release(&t.db, g, "failed").await);
    let after = [row("hold", None, 0.36, json!({})), row("release", Some(id), 0.36, json!({"why": "failed"}))];
    assert_eq!(rows_of(&t.db, g).await, after);
    assert_eq!(held(&t.db, g).await, None);
    assert!(!release(&t.db, g, "failed").await);
    assert_eq!(settle(&t.db, g, Some(0.36)).await, None, "a released hold is not settled later");
    assert_eq!(rows_of(&t.db, g).await, after);

    // a new hold on the same generation (a resend elsewhere) is closed on its own
    let second = place_hold(&t.db, &o, g, 0.70).await;
    assert_eq!(ledger::open_hold(&t.db, g).await.unwrap(), Some((second, 0.70)));
    assert_eq!(settle(&t.db, g, Some(0.45)).await, Some(0.45));
    let last: Vec<_> = rows_of(&t.db, g).await.into_iter().skip(2).collect();
    assert_eq!(last, [row("hold", None, 0.70, json!({})), row("release", Some(second), 0.70, json!({"why": "settled"})), row("settle", Some(second), 0.45, json!({}))]);
}

#[tokio::test]
async fn a_second_hold_while_one_is_open_is_refused_and_writes_nothing() {
    let t = app().await;
    let o = owner(&t.db).await;
    let g = insert_generation(&t.db, o.user, o.project).await;
    place_hold(&t.db, &o, g, 0.36).await;
    let mut tx = t.db.begin().await.unwrap();
    let h = HoldFor { generation: g, user: o.user, project: o.project, account: o.account, provider: "revana", model: "seedance-2.5", actor: "human" };
    assert!(ledger::hold(&mut tx, &h, 0.70).await.is_err());
    for bad in [-0.01, f64::NAN, f64::INFINITY] {
        let other = insert_generation(&t.db, o.user, o.project).await;
        assert!(ledger::hold(&mut tx, &HoldFor { generation: other, ..h }, bad).await.is_err(), "{bad}");
    }
    tx.commit().await.unwrap();
    let holds: i64 = sqlx::query_scalar("SELECT count(*) FROM usage_ledger").fetch_one(&t.db).await.unwrap();
    assert_eq!(holds, 1);
    assert_eq!(held(&t.db, g).await, Some(0.36));
}

#[tokio::test]
async fn a_settle_without_a_reported_charge_and_one_above_the_hold() {
    let t = app().await;
    let o = owner(&t.db).await;
    let g = insert_generation(&t.db, o.user, o.project).await;
    let id = place_hold(&t.db, &o, g, 0.36).await;
    assert_eq!(settle(&t.db, g, None).await, Some(0.36));
    assert_eq!(rows_of(&t.db, g).await[2], row("settle", Some(id), 0.36, json!({"estimated": true})));

    let over = insert_generation(&t.db, o.user, o.project).await;
    let over_id = place_hold(&t.db, &o, over, 0.36).await;
    assert_eq!(settle(&t.db, over, Some(0.50)).await, Some(0.50));
    assert_eq!(rows_of(&t.db, over).await[2], row("settle", Some(over_id), 0.50, json!({})), "the charge is recorded as it is");
    let audits: Vec<(String, Value)> =
        sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'settle_over_hold'").fetch_all(&t.db).await.unwrap();
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0].0, over.to_string());
    assert_eq!((audits[0].1["hold"].as_f64(), audits[0].1["charge"].as_f64()), (Some(0.36), Some(0.50)));

    // a zero charge is a charge (a provider that billed nothing), not a missing one
    let free = insert_generation(&t.db, o.user, o.project).await;
    let free_id = place_hold(&t.db, &o, free, 0.36).await;
    assert_eq!(settle(&t.db, free, Some(0.0)).await, Some(0.0));
    assert_eq!(rows_of(&t.db, free).await[2], row("settle", Some(free_id), 0.0, json!({})));
    // a figure that is no charge at all (negative, not a number) settles the hold's own amount as an estimate
    let odd = insert_generation(&t.db, o.user, o.project).await;
    let odd_id = place_hold(&t.db, &o, odd, 0.36).await;
    assert_eq!(settle(&t.db, odd, Some(f64::NAN)).await, Some(0.36));
    assert_eq!(rows_of(&t.db, odd).await[2], row("settle", Some(odd_id), 0.36, json!({"estimated": true})));
    let audits: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'settle_over_hold'").fetch_one(&t.db).await.unwrap();
    assert_eq!(audits, 1);
}

#[tokio::test]
async fn two_closers_at_once_close_the_hold_once() {
    let t = app().await;
    let o = owner(&t.db).await;
    for round in 0..5 {
        let g = insert_generation(&t.db, o.user, o.project).await;
        place_hold(&t.db, &o, g, 0.45).await;
        let (a, b) = (t.db.clone(), t.db.clone());
        let settling = tokio::spawn(async move { settle(&a, g, Some(0.45)).await.is_some() });
        let releasing = tokio::spawn(async move { release(&b, g, "failed").await });
        let (settled, released) = (settling.await.unwrap(), releasing.await.unwrap());
        assert!(settled != released, "round {round}: exactly one closes it (settled {settled}, released {released})");
        let kinds: Vec<String> = rows_of(&t.db, g).await.into_iter().map(|r| r.0).collect();
        let want: &[&str] = if settled { &["hold", "release", "settle"] } else { &["hold", "release"] };
        assert_eq!(kinds, want, "round {round}");
        assert_eq!(held(&t.db, g).await, None);
    }
}

#[tokio::test]
async fn the_ledger_lock_is_one_lock_for_everyone_until_commit() {
    let t = app().await;
    let mut first = t.db.begin().await.unwrap();
    ledger::lock(&mut first).await.unwrap();
    let key: (i64, i64, i64) = sqlx::query_as(
        "SELECT classid::bigint, objid::bigint, objsubid::bigint FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid()",
    )
    .fetch_one(&mut *first)
    .await
    .unwrap();
    assert_eq!(key, (i64::from(LEDGER_LOCK_CLASS), 0, 2), "pg_advisory_xact_lock(6000004, 0)");

    let db = t.db.clone();
    let second = tokio::spawn(async move {
        let mut tx = db.begin().await.unwrap();
        ledger::lock(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!second.is_finished(), "the second taker waits for the first one's commit");
    first.commit().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), second).await.expect("the second taker goes on").unwrap();
}

async fn force(db: &PgPool, generation: Uuid, state: i16, cost: Option<f64>) {
    sqlx::query("UPDATE generations SET state = $2, provider_cost_usd = $3::float8::numeric WHERE id = $1")
        .bind(generation)
        .bind(state)
        .bind(cost)
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_sweep_closes_holds_of_finished_rows() {
    let t = app().await;
    let o = owner(&t.db).await;
    let failed = insert_generation(&t.db, o.user, o.project).await;
    let done = insert_generation(&t.db, o.user, o.project).await;
    let running = insert_generation(&t.db, o.user, o.project).await;
    let (f_id, d_id, r_id) = (place_hold(&t.db, &o, failed, 0.36).await, place_hold(&t.db, &o, done, 0.45).await, place_hold(&t.db, &o, running, 0.45).await);
    force(&t.db, failed, 3, None).await;
    force(&t.db, done, 2, Some(0.4)).await;
    force(&t.db, running, 1, None).await;

    assert_eq!(ledger::sweep(&t.db).await.unwrap(), 2);
    assert_eq!(rows_of(&t.db, failed).await, [row("hold", None, 0.36, json!({})), row("release", Some(f_id), 0.36, json!({"why": "failed"}))]);
    assert_eq!(rows_of(&t.db, done).await[1..], [row("release", Some(d_id), 0.45, json!({"why": "settled"})), row("settle", Some(d_id), 0.4, json!({}))]);
    assert_eq!(rows_of(&t.db, running).await, [row("hold", None, 0.45, json!({}))]);
    assert_eq!(ledger::open_hold(&t.db, running).await.unwrap(), Some((r_id, 0.45)));
    assert_eq!((held(&t.db, failed).await, held(&t.db, done).await, held(&t.db, running).await), (None, None, Some(0.45)));
    assert_eq!(ledger::sweep(&t.db).await.unwrap(), 0, "a second sweep finds nothing");
}

#[tokio::test]
async fn the_server_closes_old_holds_when_it_starts() {
    let mut t = app().await;
    let o = owner(&t.db).await;
    let cancelled = insert_generation(&t.db, o.user, o.project).await;
    let unpaid_done = insert_generation(&t.db, o.user, o.project).await;
    let paid_then_unreadable = insert_generation(&t.db, o.user, o.project).await;
    let c_id = place_hold(&t.db, &o, cancelled, 0.36).await;
    let u_id = place_hold(&t.db, &o, unpaid_done, 0.45).await;
    let p_id = place_hold(&t.db, &o, paid_then_unreadable, 0.45).await;
    force(&t.db, cancelled, 4, None).await;
    force(&t.db, unpaid_done, 2, None).await;
    force(&t.db, paid_then_unreadable, 3, Some(0.42)).await;

    t.stop_server().await;
    t.start_server().await;
    assert_eq!(rows_of(&t.db, cancelled).await[1..], [row("release", Some(c_id), 0.36, json!({"why": "cancelled"}))]);
    assert_eq!(rows_of(&t.db, unpaid_done).await[2], row("settle", Some(u_id), 0.45, json!({"estimated": true})));
    // a video the provider charged for that then could not be read stays paid for
    assert_eq!(rows_of(&t.db, paid_then_unreadable).await[2], row("settle", Some(p_id), 0.42, json!({})));
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE held_usd IS NOT NULL").fetch_one(&t.db).await.unwrap();
    assert_eq!(open, 0);
}
