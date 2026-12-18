mod common;

use common::*;
use sqlx::PgPool;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::admin;
use takes_server::budgets::{self, Period, Scope};
use takes_server::cli::{run, BudgetAction, Command};
use takes_server::ledger;
use uuid::Uuid;

const PERSON_DAY: &str = "You have reached your limit for today. Ask your manager.";
const PERSON_MONTH: &str = "You have reached your limit for this month. Ask your manager.";
const TEAM_DAY: &str = "Your team has reached its limit for today. Ask your manager.";

/// A server routed to a stand-in, one editor and a project of theirs.
async fn ready(configure: impl FnOnce(&mut takes_server::Config)) -> (TestApp, TestUser, String) {
    let mut t = app_with(configure).await;
    t.with_standin(50).await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (t, a, p)
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

fn message(v: &Value) -> &str {
    v["error"]["message"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

fn assert_clean(v: &Value) {
    for key in all_keys(v) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {v}");
        }
    }
    let text = v.to_string();
    assert!(!text.contains("held") && !text.contains("0.45") && !text.contains("usd"), "{text}");
}

async fn ledger_rows(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM usage_ledger").fetch_one(db).await.unwrap()
}

async fn generations_of(db: &PgPool, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM generations WHERE user_id = $1").bind(user).fetch_one(db).await.unwrap()
}

/// The open hold of the generation in an answer.
async fn held(db: &PgPool, g: &Value) -> Option<f64> {
    let id: Uuid = g["id"].as_str().expect("a generation id").parse().unwrap();
    sqlx::query_scalar("SELECT held_usd::float8 FROM generations WHERE id = $1").bind(id).fetch_one(db).await.unwrap()
}

/// A spend already settled for `user`, dated `at_sql` (an SQL expression of a timestamptz): a hold, its release and
/// its settle, all at that time (no generation: only the money counts).
async fn settled_at(db: &PgPool, user: Uuid, usd: f64, at_sql: &str) {
    let hold: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "INSERT INTO usage_ledger (kind, user_id, provider, model, amount_usd, at) VALUES ('hold', $1, 'revana', 'seedance-2.5', $2::float8::numeric, {at_sql}) RETURNING id"
    )))
    .bind(user)
    .bind(usd)
    .fetch_one(db)
    .await
    .unwrap();
    for kind in ["release", "settle"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO usage_ledger (kind, hold_id, user_id, provider, model, amount_usd, at) VALUES ($1, $2, $3, 'revana', 'seedance-2.5', $4::float8::numeric, {at_sql})"
        )))
        .bind(kind)
        .bind(hold)
        .bind(user)
        .bind(usd)
        .execute(db)
        .await
        .unwrap();
    }
}

/// Releases every open hold (the rows stay as they are).
async fn release_all(db: &PgPool) {
    let open: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM generations WHERE held_usd IS NOT NULL").fetch_all(db).await.unwrap();
    for id in open {
        let mut tx = db.begin().await.unwrap();
        assert!(ledger::release(&mut tx, id, "test").await.unwrap());
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn a_submit_places_one_hold_at_the_list_price() {
    let (t, a, p) = ready(|_| {}).await;
    let (s, g) = t.submit(&a, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let account: Uuid = sqlx::query_scalar("SELECT id FROM provider_accounts WHERE label = 'standin'").fetch_one(&t.db).await.unwrap();
    let rows: Vec<(String, f64, Option<Uuid>, Option<Uuid>, Option<String>, Option<String>, Option<Uuid>, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT kind, amount_usd::float8, user_id, project_id, provider, model, provider_account_id, generation_id, actor FROM usage_ledger",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    let id: Uuid = g["id"].as_str().unwrap().parse().unwrap();
    let project: Uuid = p.parse().unwrap();
    assert_eq!(
        rows,
        [(
            "hold".to_string(),
            0.45,
            Some(a.id),
            Some(project),
            Some("revana".to_string()),
            Some("seedance-2.5".to_string()),
            Some(account),
            Some(id),
            "human".to_string()
        )]
    );
    assert_eq!(held(&t.db, &g).await, Some(0.45));
    // the row names the provider by the account's provider, not the adapter's id (C1)
    let provider: String = sqlx::query_scalar("SELECT provider FROM generations WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!(provider, "revana");
    assert_clean(&g);
    let (status, changes) = t.get(Some(&a.token), "/v1/changes?after=0").await;
    assert_eq!(status, StatusCode::OK, "{changes}");
    assert!(changes.to_string().contains(&id.to_string()), "{changes}");
    assert_clean(&changes);
}

#[tokio::test]
async fn a_replayed_request_holds_once() {
    let (t, a, p) = ready(|_| {}).await;
    let body = json!({"client_key": "r".repeat(32), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
                      "prompt": "a cat", "params": {"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}, "refs": []});
    let (s1, g1) = t.submit_body(&a, body.clone()).await;
    let (s2, g2) = t.submit_body(&a, body.clone()).await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK), "{g1} {g2}");
    assert_eq!(g1["id"], g2["id"]);
    // and at the same instant
    let mut other = body.clone();
    other["client_key"] = json!("q".repeat(32));
    let (r1, r2, r3) = tokio::join!(t.submit_body(&a, other.clone()), t.submit_body(&a, other.clone()), t.submit_body(&a, other));
    let mut statuses = [r1.0, r2.0, r3.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::OK, StatusCode::CREATED]);
    let holds: Vec<(Uuid, f64)> =
        sqlx::query_as("SELECT generation_id, amount_usd::float8 FROM usage_ledger WHERE kind = 'hold' ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(holds.len(), 2, "{holds:?}");
    assert_eq!(holds[0], (g1["id"].as_str().unwrap().parse().unwrap(), 0.45));
    assert_eq!(holds[1], (r1.1["id"].as_str().unwrap().parse().unwrap(), 0.45));
    assert_eq!(ledger_rows(&t.db).await, 2);
}

#[tokio::test]
async fn a_person_over_their_day_limit_is_refused_with_the_sentence() {
    let (t, a, p) = ready(|_| {}).await;
    admin::set_budget(&t.db, Scope::User, Some(&a.email), Period::Day, 1.00).await.unwrap();
    for n in 0..2 {
        let (s, g) = t.submit(&a, &p, &format!("cat {n}")).await;
        assert_eq!(s, StatusCode::CREATED, "{g}");
    }
    let (s, e) = t.submit(&a, &p, "one more").await;
    assert_eq!((s, code(&e), message(&e)), (StatusCode::PAYMENT_REQUIRED, "over_limit", PERSON_DAY));
    assert!(!message(&e).chars().any(|c| c.is_ascii_digit()) && !message(&e).contains('$'), "{e}");
    assert_clean(&e);
    // nothing was written for it
    assert_eq!(generations_of(&t.db, a.id).await, 2);
    assert_eq!(ledger_rows(&t.db).await, 2);
    // another editor has no row and there is no default: no limit
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    for n in 0..3 {
        assert_eq!(t.submit(&b, &q, &format!("bo {n}")).await.0, StatusCode::CREATED);
    }
    // a released hold no longer counts
    release_all(&t.db).await;
    assert_eq!(t.submit(&a, &p, "after the release").await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn the_default_applies_until_a_person_has_their_own() {
    let (t, a, p) = ready(|_| {}).await;
    admin::set_budget(&t.db, Scope::User, None, Period::Month, 0.50).await.unwrap();
    assert_eq!(t.submit(&a, &p, "first").await.0, StatusCode::CREATED);
    let (s, e) = t.submit(&a, &p, "second").await;
    assert_eq!((s, code(&e), message(&e)), (StatusCode::PAYMENT_REQUIRED, "over_limit", PERSON_MONTH));
    // the default holds for another person as well
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    assert_eq!(t.submit(&b, &q, "first").await.0, StatusCode::CREATED);
    assert_eq!(t.submit(&b, &q, "second").await.0, StatusCode::PAYMENT_REQUIRED);
    // ann's own row beats the default
    admin::set_budget(&t.db, Scope::User, Some(&a.email), Period::Month, 5.00).await.unwrap();
    assert_eq!(budgets::limits_of(&t.db, Some(a.id)).await.unwrap(), (None, Some(5.0)));
    assert_eq!(budgets::limits_of(&t.db, Some(b.id)).await.unwrap(), (None, Some(0.5)));
    assert_eq!(t.submit(&a, &p, "second again").await.0, StatusCode::CREATED);
    assert_eq!(t.submit(&b, &q, "second again").await.0, StatusCode::PAYMENT_REQUIRED);
    // cleared: the default is back
    assert!(admin::clear_budget(&t.db, Scope::User, Some(&a.email), Period::Month).await.unwrap());
    assert!(!admin::clear_budget(&t.db, Scope::User, Some(&a.email), Period::Month).await.unwrap(), "nothing left to clear");
    assert_eq!(budgets::limits_of(&t.db, Some(a.id)).await.unwrap(), (None, Some(0.5)));
    let (s, e) = t.submit(&a, &p, "third").await;
    assert_eq!((s, message(&e)), (StatusCode::PAYMENT_REQUIRED, PERSON_MONTH));
    // no default and no own row: no limit
    assert!(admin::clear_budget(&t.db, Scope::User, None, Period::Month).await.unwrap());
    assert_eq!(budgets::limits_of(&t.db, Some(a.id)).await.unwrap(), (None, None));
    assert_eq!(t.submit(&a, &p, "fourth").await.0, StatusCode::CREATED);
    // a person that does not exist cannot get a limit
    let e = admin::set_budget(&t.db, Scope::User, Some("nobody@test.local"), Period::Day, 1.0).await.unwrap_err();
    assert_eq!(e.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settled_spend_counts_and_yesterday_does_not() {
    let (t, a, p) = ready(|_| {}).await;
    // 0.95 settled now + a 0.45 request > 1.00
    settled_at(&t.db, a.id, 0.95, "now()").await;
    admin::set_budget(&t.db, Scope::User, Some(&a.email), Period::Day, 1.00).await.unwrap();
    let (s, e) = t.submit(&a, &p, "over").await;
    assert_eq!((s, message(&e)), (StatusCode::PAYMENT_REQUIRED, PERSON_DAY));
    let spend = budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap();
    assert_eq!((spend.day_usd, spend.month_usd, spend.held_usd), (0.95, 0.95, 0.0));
    // the same settle 26 h ago is not today's
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    settled_at(&t.db, b.id, 0.95, "now() - interval '26 hours'").await;
    admin::set_budget(&t.db, Scope::User, Some(&b.email), Period::Day, 1.00).await.unwrap();
    let (s, g) = t.submit(&b, &q, "fine").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let spend = budgets::spend_of(&t.db, Some(b.id), "UTC").await.unwrap();
    assert_eq!((spend.day_usd, spend.held_usd), (0.0, 0.45));
    // the team sees both people
    let team = budgets::spend_of(&t.db, None, "UTC").await.unwrap();
    assert_eq!((team.day_usd, team.held_usd), (0.95, 0.45));
}

#[tokio::test]
async fn the_budget_day_follows_the_configured_time_zone() {
    let (t, c, p) = ready(|cfg| cfg.budget_tz = "Asia/Karachi".to_string()).await;
    // Karachi is UTC+5 all year: half past midnight there is 19:30 UTC the day before
    let today_there = "(date_trunc('day', now() AT TIME ZONE 'Asia/Karachi') + interval '30 minutes') AT TIME ZONE 'Asia/Karachi'";
    let yesterday_there = "(date_trunc('day', now() AT TIME ZONE 'Asia/Karachi') - interval '30 minutes') AT TIME ZONE 'Asia/Karachi'";
    settled_at(&t.db, c.id, 0.95, today_there).await;
    admin::set_budget(&t.db, Scope::User, Some(&c.email), Period::Day, 1.00).await.unwrap();
    let (s, e) = t.submit(&c, &p, "over").await;
    assert_eq!((s, message(&e)), (StatusCode::PAYMENT_REQUIRED, PERSON_DAY));
    assert_eq!(budgets::spend_of(&t.db, Some(c.id), "Asia/Karachi").await.unwrap().day_usd, 0.95);
    // by the UTC calendar the same settle (19:30 UTC) was yesterday once the UTC date has caught up with Karachi's (from
    // 05:00 there) and is today before that (C10: no hour of the day fails); one transaction, so both reads share now()
    let mut tx = t.db.begin().await.unwrap();
    let caught_up: bool = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date = (now() AT TIME ZONE 'Asia/Karachi')::date")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let utc_day = budgets::spend_of(&mut *tx, Some(c.id), "UTC").await.unwrap().day_usd;
    assert_eq!(utc_day, if caught_up { 0.0 } else { 0.95 }, "the UTC date has caught up with Karachi's: {caught_up}");
    tx.rollback().await.unwrap();

    let d = t.editor("dee").await;
    let q = t.project(&d, "Dee's").await;
    settled_at(&t.db, d.id, 0.95, yesterday_there).await;
    admin::set_budget(&t.db, Scope::User, Some(&d.email), Period::Day, 1.00).await.unwrap();
    let (s, g) = t.submit(&d, &q, "fine").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_eq!(budgets::spend_of(&t.db, Some(d.id), "Asia/Karachi").await.unwrap().day_usd, 0.0);
}

#[tokio::test]
async fn a_time_zone_postgres_does_not_know_stops_the_start() {
    let (db, url) = test_db().await;
    db.close().await;
    let media = tempfile::tempdir().unwrap();
    let mut cfg = takes_server::Config::for_tests(url.clone(), media.path().to_path_buf());
    cfg.budget_tz = "Mars/Olympus".to_string();
    let e = takes_server::start(cfg.clone(), false).await.err().expect("the start is refused");
    assert_eq!(e, "TAKES_BUDGET_TZ is not a time zone Postgres knows");
    cfg.budget_tz = "Asia/Karachi".to_string();
    let running = takes_server::start(cfg, false).await.expect("a known zone starts");
    running.stop().await;
    drop_db(&url).await;
}

#[tokio::test]
async fn two_people_at_the_edge_of_the_team_limit() {
    let (t, a, p) = ready(|_| {}).await;
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    admin::set_budget(&t.db, Scope::Team, None, Period::Day, 0.50).await.unwrap();
    for round in 0..20 {
        let (pa, pb) = (format!("a {round}"), format!("b {round}"));
        let (ra, rb) = tokio::join!(t.submit(&a, &p, &pa), t.submit(&b, &q, &pb));
        let answers = [&ra, &rb];
        let created = answers.iter().filter(|(s, _)| *s == StatusCode::CREATED).count();
        let refused = answers.iter().filter(|(s, e)| *s == StatusCode::PAYMENT_REQUIRED && message(e) == TEAM_DAY && code(e) == "over_limit").count();
        assert_eq!((created, refused), (1, 1), "round {round}: {ra:?} {rb:?}");
        let open: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE held_usd IS NOT NULL").fetch_one(&t.db).await.unwrap();
        assert_eq!(open, 1, "round {round}");
        release_all(&t.db).await;
    }
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM usage_ledger WHERE kind = 'hold'").fetch_one(&t.db).await.unwrap(), 20);
}

#[tokio::test]
async fn a_reference_too_large_for_the_provider_is_refused_in_plain_words() {
    let (t, a, p) = ready(|_| {}).await;
    let dir = tempfile::tempdir().unwrap();
    let video = std::fs::read(tiny_mp4(dir.path(), 5, 320, 240, false).await).unwrap();
    let h = t.upload_ref(&a.token, &video, "mp4").await;
    let body = |key: &str| {
        json!({"client_key": key, "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs", "prompt": "like Video1",
               "params": {"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": true},
               "refs": [{"role": "video", "hash": h, "name": "Video1"}]})
    };
    let hash = takes_core::types::Hash128::from_hex(&h).unwrap().0.to_vec();
    // 50 MB is Revana's limit for a video: exactly that passes
    sqlx::query("UPDATE ref_files SET bytes = 50000000 WHERE hash = $1").bind(&hash).execute(&t.db).await.unwrap();
    assert_eq!(t.submit_body(&a, body(&"a".repeat(32))).await.0, StatusCode::CREATED);
    sqlx::query("UPDATE ref_files SET bytes = 60000000 WHERE hash = $1").bind(&hash).execute(&t.db).await.unwrap();
    let (s, e) = t.submit_body(&a, body(&"b".repeat(32))).await;
    assert_eq!(
        (s, code(&e), message(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, "ref_too_large", "A reference file is too large. Pictures up to 30 MB, videos up to 50 MB and sound up to 15 MB.")
    );
    assert_eq!(generations_of(&t.db, a.id).await, 1);
    assert_eq!(ledger_rows(&t.db).await, 1);
}

#[tokio::test]
async fn input_video_raises_the_hold() {
    let (t, a, p) = ready(|_| {}).await;
    let dir = tempfile::tempdir().unwrap();
    let video = std::fs::read(tiny_mp4(dir.path(), 9, 320, 240, false).await).unwrap();
    let h = t.upload_ref(&a.token, &video, "mp4").await;
    // the server's own length is what counts: 9.2 s
    sqlx::query("UPDATE ref_files SET duration_ms = 9200 WHERE hash = $1")
        .bind(takes_core::types::Hash128::from_hex(&h).unwrap().0.to_vec())
        .execute(&t.db)
        .await
        .unwrap();
    let body = json!({"client_key": "v".repeat(32), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs", "prompt": "like Video1",
                      "params": {"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": true},
                      "refs": [{"role": "video", "hash": h, "name": "Video1"}]});
    let (s, g) = t.submit_body(&a, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    // (6 + 10) s x 0.06
    assert_eq!(held(&t.db, &g).await, Some(0.96));
    // a picture adds nothing
    let pic = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let body = json!({"client_key": "w".repeat(32), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs", "prompt": "like Image1",
                      "params": {"duration": 6, "aspect_ratio": "9:16", "resolution": "720p", "sound": true},
                      "refs": [{"role": "image", "hash": pic, "name": "Image1"}]});
    let (s, g) = t.submit_body(&a, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_eq!(held(&t.db, &g).await, Some(1.26));
}

#[tokio::test]
async fn the_hold_margin_of_the_account_raises_the_hold() {
    let (t, a, p) = ready(|_| {}).await;
    for (options, want) in [(json!({"hold_margin": 1.45}), 0.6525), (json!({"hold_margin": 0.5}), 0.45), (json!({"hold_margin": "x"}), 0.45)] {
        sqlx::query("UPDATE provider_accounts SET options = $1 WHERE label = 'standin'").bind(&options).execute(&t.db).await.unwrap();
        // the route is read fresh for each submit
        let (s, g) = t.submit(&a, &p, "margin").await;
        assert_eq!(s, StatusCode::CREATED, "{g}");
        assert_eq!(held(&t.db, &g).await, Some(want), "{options}");
    }
}

#[tokio::test]
async fn a_model_without_a_price_on_the_routed_provider_has_no_route() {
    let (t, a, p) = ready(|_| {}).await;
    // the price row of the routed account's provider is gone (a price is looked up by provider_accounts.provider)
    sqlx::query("UPDATE price_table SET provider = 'elsewhere' WHERE provider = 'revana'").execute(&t.db).await.unwrap();
    let (s, e) = t.submit(&a, &p, "unpriced").await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "no_route"), "{e}");
    assert_eq!(ledger_rows(&t.db).await, 0);
}

#[tokio::test]
async fn the_budget_commands() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let a = t.editor("ann").await;
    let cmd = |action: BudgetAction| Command::Budget { action };
    let set = |scope: &str, email: Option<&str>, period: &str, usd: f64| {
        cmd(BudgetAction::Set { scope: scope.parse().unwrap(), email: email.map(str::to_string), period: period.parse().unwrap(), usd })
    };
    let clear = |scope: &str, email: Option<&str>, period: &str| {
        cmd(BudgetAction::Clear { scope: scope.parse().unwrap(), email: email.map(str::to_string), period: period.parse().unwrap() })
    };
    let list = || async { run(cmd(BudgetAction::List), cfg.clone(), || unreachable!()).await.unwrap() };

    assert_eq!(run(set("team", None, "day", 150.0), cfg.clone(), || unreachable!()).await.unwrap(), "team limit per day set");
    assert_eq!(list().await, "team day 150.00");
    assert_eq!(run(set("user", None, "month", 300.0), cfg.clone(), || unreachable!()).await.unwrap(), "limit per month for everyone set");
    assert_eq!(run(set("user", Some(&a.email), "day", 25.0), cfg.clone(), || unreachable!()).await.unwrap(), format!("limit per day for {} set", a.email));
    assert_eq!(list().await, format!("team day 150.00\nuser * month 300.00\nuser {} day 25.00", a.email));
    assert_eq!(admin::list_budgets(&t.db).await.unwrap(), ["team day 150.00".to_string(), "user * month 300.00".to_string(), format!("user {} day 25.00", a.email)]);
    // a new figure replaces the old one
    run(set("team", None, "day", 120.5), cfg.clone(), || unreachable!()).await.unwrap();
    assert_eq!(admin::list_budgets(&t.db).await.unwrap()[0], "team day 120.50");

    // --email belongs to scope user only; a figure below 0 or not a number is refused
    let e = run(set("team", Some(&a.email), "day", 5.0), cfg.clone(), || unreachable!()).await.unwrap_err();
    assert!(e.contains("--email") && e.contains("user"), "{e}");
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        let e = run(set("team", None, "day", bad), cfg.clone(), || unreachable!()).await.unwrap_err();
        assert!(e.contains("0 or more"), "{e}");
    }
    assert!(run(set("user", Some("nobody@test.local"), "day", 5.0), cfg.clone(), || unreachable!()).await.is_err());
    assert!("week".parse::<Period>().is_err() && "everyone".parse::<Scope>().is_err());

    assert_eq!(run(clear("team", None, "day"), cfg.clone(), || unreachable!()).await.unwrap(), "team limit per day cleared");
    assert_eq!(run(clear("team", None, "day"), cfg.clone(), || unreachable!()).await.unwrap(), "there was no team limit per day");
    run(clear("user", None, "month"), cfg.clone(), || unreachable!()).await.unwrap();
    run(clear("user", Some(&a.email), "day"), cfg.clone(), || unreachable!()).await.unwrap();
    assert_eq!(list().await, "no limits are set");
    assert!(admin::list_budgets(&t.db).await.unwrap().is_empty());

    // the audit log has each change with its scope, person, period and figure
    let audits: Vec<(String, String, Value)> =
        sqlx::query_as("SELECT action, subject, detail FROM audit_log WHERE action LIKE 'budget_%' ORDER BY id").fetch_all(&t.db).await.unwrap();
    let actions: Vec<&str> = audits.iter().map(|(a, _, _)| a.as_str()).collect();
    assert_eq!(actions, ["budget_set", "budget_set", "budget_set", "budget_set", "budget_cleared", "budget_cleared", "budget_cleared"]);
    assert_eq!(audits[0].2, json!({"scope": "team", "user": null, "email": null, "period": "day", "usd": 150.0}));
    assert_eq!(audits[2].2, json!({"scope": "user", "user": a.id.to_string(), "email": a.email, "period": "day", "usd": 25.0}));
    assert_eq!(audits[4].2, json!({"scope": "team", "user": null, "email": null, "period": "day", "usd": 120.5}));
    assert_eq!(audits[5].2["email"], Value::Null);
    assert_eq!(audits[5].2["period"], "month");

    // the command line parses the same words
    use clap::Parser;
    let cli = takes_server::cli::Cli::try_parse_from(["takes-server", "budget", "set", "--scope", "user", "--email", "a@x.io", "--period", "month", "--usd", "12.5"]).unwrap();
    assert!(matches!(cli.command, Some(Command::Budget { action: BudgetAction::Set { scope: Scope::User, period: Period::Month, usd, .. } }) if usd == 12.5));
    let cli = takes_server::cli::Cli::try_parse_from(["takes-server", "budget", "set", "--scope", "team", "--period", "day", "--usd", "-1"]).unwrap();
    assert!(matches!(cli.command, Some(Command::Budget { action: BudgetAction::Set { usd, .. } }) if usd == -1.0), "a negative figure reaches the check");
    assert!(takes_server::cli::Cli::try_parse_from(["takes-server", "budget", "set", "--scope", "all", "--period", "day", "--usd", "1"]).is_err());
}
