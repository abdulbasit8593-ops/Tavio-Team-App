//! The cost report (phase 5, `GET /v1/admin/cost`): managers only; what was settled, grouped by person, project, model,
//! provider or actor; since 7d, 24h, 4w, today, month or a date, read in `TAKES_BUDGET_TZ`; the sums are the settle
//! rows of the ledger and nothing else.

mod common;
#[path = "common/phase5.rs"]
mod phase5;

use common::*;
use phase5::*;
use takes_server::auth::Role;
use uuid::Uuid;

/// (key, name, videos, spent) of each row of a cost answer.
fn rows_of(v: &Value) -> Vec<(String, String, i64, f64)> {
    v["rows"]
        .as_array()
        .unwrap_or_else(|| panic!("rows, got {v}"))
        .iter()
        .map(|r| (r["key"].as_str().unwrap().to_string(), r["name"].as_str().unwrap().to_string(), r["videos"].as_i64().unwrap(), r["spent_usd"].as_f64().unwrap()))
        .collect()
}

fn assert_rows(v: &Value, want: &[(&str, &str, i64, f64)]) {
    let got = rows_of(v);
    assert_eq!(got.len(), want.len(), "{v}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1.as_str(), g.2), (w.0, w.1, w.2), "{v}");
        assert!(same_usd(g.3, w.3), "{} spent {} not {}: {v}", g.0, g.3, w.3);
    }
}

#[tokio::test]
async fn the_cost_report_is_for_managers_only() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let m = t.user("mia", Role::Manager).await;
    let boss = t.user("ada", Role::Admin).await;
    let (a_agent, _) = agent_token(&t, &a).await;
    let (m_agent, _) = agent_token(&t, &m).await;
    for token in [&a.token, &a_agent] {
        let (s, e) = t.get(Some(token), "/v1/admin/cost").await;
        assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"));
        assert_no_money(&e);
    }
    let (s, e) = t.get(None, "/v1/admin/cost").await;
    assert_eq!((s, code(&e)), (StatusCode::UNAUTHORIZED, "unauthorized"));
    let (s, _) = t.get(Some("x".repeat(43).as_str()), "/v1/admin/cost").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    for token in [&m.token, &m_agent, &boss.token] {
        let (s, v) = t.get(Some(token), "/v1/admin/cost").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!((v["by"].as_str(), v["rows"].clone(), v["total_usd"].as_f64(), v["videos"].as_i64()), (Some("user"), json!([]), Some(0.0), Some(0)), "{v}");
    }
}

#[tokio::test]
async fn grouped_by_person_project_model_provider_or_actor_and_the_sums_are_the_settle_rows() {
    let mut t = ready().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let m = t.user("mia", Role::Manager).await;
    let (a_agent, _) = agent_token(&t, &a).await;
    let one = t.project(&a, "One").await;
    let two = t.project(&b, "Two").await;

    // on Revana: ann's own two rows (0.30 and 0.20) and her agent's one (0.70), bo's one (0.40), one failed and one held
    let v = send_batch(&t, &a.token, &one, "a1", &rows(2)).await.1;
    let a1 = v["batch"].as_str().unwrap().to_string();
    settle_row(&t, id_of(&t.db, &a1, "k1").await, 0.30).await;
    settle_row(&t, id_of(&t.db, &a1, "k2").await, 0.20).await;
    let v = send_batch(&t, &a_agent, &one, "a2", &rows(1)).await.1;
    let a2 = v["batch"].as_str().unwrap().to_string();
    settle_row(&t, id_of(&t.db, &a2, "k1").await, 0.70).await;
    let v = send_batch(&t, &b.token, &two, "b1", &rows(3)).await.1;
    let b1 = v["batch"].as_str().unwrap().to_string();
    settle_row(&t, id_of(&t.db, &b1, "k1").await, 0.40).await;
    fail_row(&t, id_of(&t.db, &b1, "k2").await, "provider_error").await;
    // then Kie takes the model: bo's next row is settled there (0.60, its hold was 0.70)
    t.with_standin_kie(50).await;
    let v = send_batch(&t, &b.token, &two, "b2", &rows(1)).await.1;
    let b2 = v["batch"].as_str().unwrap().to_string();
    settle_row(&t, id_of(&t.db, &b2, "k1").await, 0.60).await;
    // a cancelled row is released, never settled
    let v = send_batch(&t, &b.token, &two, "b3", &rows(1)).await.1;
    let b3 = v["batch"].as_str().unwrap().to_string();
    let (s, _) = t.post(Some(&b.token), &format!("/v1/generations/{}/cancel", id_of(&t.db, &b3, "k1").await), json!({})).await;
    assert_eq!(s, StatusCode::OK);

    let report = |by: &str| {
        let path = format!("/v1/admin/cost?by={by}&since=7d");
        let t = &t;
        let token = m.token.clone();
        async move {
            let (s, v) = t.get(Some(&token), &path).await;
            assert_eq!(s, StatusCode::OK, "{v}");
            v
        }
    };
    let by_user = report("user").await;
    assert_rows(&by_user, &[(a.email.as_str(), "ann", 3, 1.20), (b.email.as_str(), "bo", 2, 1.00)]);
    assert_rows(&report("project").await, &[("p10", "One", 3, 1.20), ("p11", "Two", 2, 1.00)]);
    assert_rows(&report("model").await, &[("seedance-2.5", "", 5, 2.20)]);
    assert_rows(&report("provider").await, &[("revana", "", 4, 1.60), ("kie", "", 1, 0.60)]);
    assert_rows(&report("actor").await, &[("human", "", 4, 1.50), ("agent", "", 1, 0.70)]);
    // the word is read in any case
    assert_eq!(report("ACTOR").await["by"].as_str(), Some("actor"));

    // the totals: the settle rows and nothing else; what is held now is every open hold (bo's queued row, 0.45)
    for by in ["user", "project", "model", "provider", "actor"] {
        let v = report(by).await;
        assert!(same_usd(v["total_usd"].as_f64().unwrap(), 2.20) && v["videos"].as_i64() == Some(5), "{v}");
        let sum: f64 = rows_of(&v).iter().map(|r| r.3).sum();
        assert!(same_usd(sum, settled_sum(&t.db).await), "{by}: the rows add up to the settle rows");
        assert!(same_usd(v["held_usd"].as_f64().unwrap(), 0.45), "{v}");
    }
    let open: f64 = sqlx::query_scalar("SELECT COALESCE(sum(held_usd), 0)::float8 FROM generations").fetch_one(&t.db).await.unwrap();
    assert!(same_usd(open, 0.45));
    // each group's sum is that group's settle rows, by SQL
    let by_sql: Vec<(String, f64)> = sqlx::query_as(
        "SELECT u.email, sum(l.amount_usd)::float8 FROM usage_ledger l JOIN users u ON u.id = l.user_id WHERE l.kind = 'settle' GROUP BY 1 ORDER BY 2 DESC",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    let from_report: Vec<(String, f64)> = rows_of(&by_user).into_iter().map(|r| (r.0, r.3)).collect();
    assert_eq!(by_sql.len(), from_report.len());
    for (x, y) in by_sql.iter().zip(&from_report) {
        assert!(x.0 == y.0 && same_usd(x.1, y.1), "{by_sql:?} {from_report:?}");
    }
    // a word that is not a grouping
    let (s, e) = t.get(Some(&m.token), "/v1/admin/cost?by=colour").await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_by"));
    assert!(e["error"]["message"].as_str().unwrap().contains("--by user, project, model, provider or actor"), "{e}");
}

/// A settled amount at `at` (an SQL time expression), for the generation `g`, as a hold and its settle.
async fn settled_at(t: &TestApp, g: Uuid, user: Uuid, project: Uuid, amount: f64, at: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH h AS (
           INSERT INTO usage_ledger (kind, generation_id, user_id, project_id, provider, model, actor, amount_usd, at)
           VALUES ('hold', $1, $2, $3, 'revana', 'seedance-2.5', 'human', $4::float8::numeric, {at}) RETURNING id)
         INSERT INTO usage_ledger (kind, hold_id, generation_id, user_id, project_id, provider, model, actor, amount_usd, at)
         SELECT 'settle', h.id, $1, $2, $3, 'revana', 'seedance-2.5', 'human', $4::float8::numeric, {at} FROM h"
    )))
    .bind(g)
    .bind(user)
    .bind(project)
    .bind(amount)
    .execute(&t.db)
    .await
    .unwrap();
}

async fn ms_of(t: &TestApp, at: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT (extract(epoch FROM {at}) * 1000)::bigint"))).fetch_one(&t.db).await.unwrap()
}

/// What was settled at or after `since_ms`, by SQL.
async fn settled_since(t: &TestApp, since_ms: i64) -> f64 {
    sqlx::query_scalar("SELECT COALESCE(sum(amount_usd), 0)::float8 FROM usage_ledger WHERE kind = 'settle' AND at >= to_timestamp($1::float8 / 1000.0)")
        .bind(since_ms as f64)
        .fetch_one(&t.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn since_7d_24h_4w_today_month_or_a_date_in_the_budget_time_zone() {
    // Karachi is UTC+5 all year: its midnight is 19:00 UTC, so a day read in UTC would show at once
    let t = ready_with(|c| c.budget_tz = "Asia/Karachi".to_string()).await;
    let a = t.editor("ann").await;
    let m = t.user("mia", Role::Manager).await;
    let p = t.project(&a, "One").await;
    let pid: Uuid = p.parse().unwrap();
    let v = send_batch(&t, &a.token, &p, "slots", &rows(10)).await.1;
    let batch = v["batch"].as_str().unwrap().to_string();
    let gens = rows_of_batch(&t.db, &batch).await;
    let midnight = "(date_trunc('day', now() AT TIME ZONE 'Asia/Karachi') AT TIME ZONE 'Asia/Karachi')";
    let month = "(date_trunc('month', now() AT TIME ZONE 'Asia/Karachi') AT TIME ZONE 'Asia/Karachi')";
    let day3 = "((date_trunc('day', now() AT TIME ZONE 'Asia/Karachi') - interval '3 days') AT TIME ZONE 'Asia/Karachi')";
    // one amount per slot (powers of two), so a total names exactly the slots it counted
    let slots: Vec<(&str, String)> = vec![
        ("1h ago", "now() - interval '1 hour'".to_string()),
        ("30h ago", "now() - interval '30 hours'".to_string()),
        ("8d ago", "now() - interval '8 days'".to_string()),
        ("29d ago", "now() - interval '29 days'".to_string()),
        ("Karachi midnight + 1 s", format!("{midnight} + interval '1 second'")),
        ("Karachi midnight - 1 s", format!("{midnight} - interval '1 second'")),
        ("month start + 1 s", format!("{month} + interval '1 second'")),
        ("month start - 1 s", format!("{month} - interval '1 second'")),
        ("3 days back + 1 s", format!("{day3} + interval '1 second'")),
        ("3 days back - 1 s", format!("{day3} - interval '1 second'")),
    ];
    let amount = |i: usize| 0.01 * f64::from(1u32 << i);
    for (i, (_, at)) in slots.iter().enumerate() {
        settled_at(&t, gens[i].0, a.id, pid, amount(i), at).await;
    }
    let cost = |since: String| {
        let t = &t;
        let token = m.token.clone();
        async move {
            let (s, v) = t.get(Some(&token), &format!("/v1/admin/cost?by=actor&since={since}")).await;
            assert_eq!(s, StatusCode::OK, "{since}: {v}");
            v
        }
    };
    let counted = |v: &Value, slot: usize| -> bool {
        let total = (v["total_usd"].as_f64().unwrap() * 100.0).round() as u64;
        total & (1 << slot) != 0
    };
    let now = now_ms();
    const HOUR: i64 = 3_600_000;

    // the hours: 24h, 7d (the default), 4w
    for (since, hours, inside, outside) in [("24h", 24, 0, 1), ("7d", 24 * 7, 1, 2), ("4w", 24 * 28, 2, 3)] {
        let v = cost(since.to_string()).await;
        let since_at = v["since_at"].as_i64().unwrap();
        assert!((since_at - (now - hours * HOUR)).abs() < 120_000, "{since}: {since_at} vs {now}");
        assert!(counted(&v, inside) && !counted(&v, outside), "{since}: {v}");
        assert!(same_usd(v["total_usd"].as_f64().unwrap(), settled_since(&t, since_at).await), "{since}: {v}");
    }
    let v = cost("7d".to_string()).await;
    let (s, default) = t.get(Some(&m.token), "/v1/admin/cost?by=actor").await;
    assert_eq!(s, StatusCode::OK);
    assert!((default["since_at"].as_i64().unwrap() - v["since_at"].as_i64().unwrap()).abs() < 120_000, "the default is 7d");
    // today and month begin at Karachi's midnight (19:00 UTC the day before), not at UTC's
    let today_start = ms_of(&t, midnight).await;
    let month_start = ms_of(&t, month).await;
    assert_eq!(today_start.rem_euclid(24 * HOUR), 19 * HOUR);
    for (since, start, inside, outside) in [("today", today_start, 4, 5), ("day", today_start, 4, 5), ("month", month_start, 6, 7)] {
        let v = cost(since.to_string()).await;
        assert_eq!(v["since_at"].as_i64(), Some(start), "{since}");
        assert!(counted(&v, inside) && !counted(&v, outside), "{since}: {v}");
        assert!(same_usd(v["total_usd"].as_f64().unwrap(), settled_since(&t, start).await), "{since}: {v}");
    }
    // a date: from that day's midnight in Karachi
    let date: String = sqlx::query_scalar("SELECT to_char(date_trunc('day', now() AT TIME ZONE 'Asia/Karachi') - interval '3 days', 'YYYY-MM-DD')").fetch_one(&t.db).await.unwrap();
    let v = cost(date.clone()).await;
    let day_start = ms_of(&t, day3).await;
    assert_eq!(v["since_at"].as_i64(), Some(day_start), "{date}: {v}");
    assert_eq!(day_start.rem_euclid(24 * HOUR), 19 * HOUR);
    assert!(counted(&v, 8) && !counted(&v, 9), "{date}: {v}");
    assert!(same_usd(v["total_usd"].as_f64().unwrap(), settled_since(&t, day_start).await), "{date}: {v}");
    let v = cost("2026-11-01".to_string()).await;
    let nov_first = ms_of(&t, "'2026-10-31 19:00:00+00'::timestamptz").await;
    assert_eq!(v["since_at"].as_i64(), Some(nov_first));

    // what cannot be read says how to say it
    for bad in ["7x", "0d", "-1d", "d", "abc", "", "2026-13-45", "2026-1-1", "\u{ff17}d", "99999999999h"] {
        let (s, e) = t.get(Some(&m.token), &format!("/v1/admin/cost?since={}", bad.replace(' ', "%20"))).await;
        assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_since"), "{bad:?}: {e}");
        assert!(e["error"]["message"].as_str().unwrap().contains("2026-11-01"), "{e}");
    }
}
