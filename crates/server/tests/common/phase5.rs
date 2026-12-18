//! Helpers of the phase 5 tests (agent tokens, batches, the listing and the cost report). Included with
//! `#[path = "common/phase5.rs"] mod phase5;` next to `mod common;`.
#![allow(dead_code)]

use std::collections::HashSet;
use std::time::{Duration, Instant};

use sqlx::PgPool;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_providers::{OutFile, OutKind};
use takes_server::queue::{self, Finished};
use uuid::Uuid;

use crate::common::*;

/// A server whose `seedance-2.5` is routed to the stand-in (workers off).
pub async fn ready() -> TestApp {
    ready_with(|_| {}).await
}

pub async fn ready_with(configure: impl FnOnce(&mut takes_server::Config)) -> TestApp {
    let mut t = app_with(configure).await;
    t.with_standin(50).await;
    t
}

/// The error code of an answer.
pub fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

/// A new agent token of `user`, made with their own sign-in: (the token, its short id).
pub async fn agent_token(t: &TestApp, user: &TestUser) -> (String, String) {
    let (s, v) = t.post(Some(&user.token), "/v1/agent-tokens", json!({"name": "claude"})).await;
    assert_eq!(s, StatusCode::CREATED, "making an agent token: {v}");
    (v["token"].as_str().expect("the token").to_string(), v["short"].as_str().expect("the short id").to_string())
}

/// A batch row of mode text, 5 s at 480p (a hold of 0.45 at the stand-in's list price).
pub fn row(key: &str, prompt: &str) -> Value {
    json!({"key": key, "prompt": prompt, "params": {"duration": 5, "resolution": "480p", "aspect_ratio": "9:16"}})
}

/// `n` rows `k1`..`kn`.
pub fn rows(n: usize) -> Vec<Value> {
    (1..=n).map(|i| row(&format!("k{i}"), &format!("shot {i}"))).collect()
}

/// `POST /v1/batches`.
pub async fn send_batch(t: &TestApp, token: &str, project: &str, name: &str, rows: &[Value]) -> (StatusCode, Value) {
    t.post(Some(token), "/v1/batches", json!({"project_id": project, "name": name, "rows": rows})).await
}

/// `POST /v1/batches` with `dry_run`.
pub async fn dry_run(t: &TestApp, token: &str, project: &str, name: &str, rows: &[Value]) -> (StatusCode, Value) {
    t.post(Some(token), "/v1/batches", json!({"project_id": project, "name": name, "rows": rows, "dry_run": true})).await
}

/// The batch's generations in the order they were sent: (id, short id, row key).
pub async fn rows_of_batch(db: &PgPool, batch_short: &str) -> Vec<(Uuid, String, String)> {
    sqlx::query_as(
        "SELECT g.id, g.short_id, g.row_key FROM generations g JOIN batches b ON b.id = g.batch_id
          WHERE b.short_id = $1 ORDER BY length(g.short_id), g.short_id",
    )
    .bind(batch_short)
    .fetch_all(db)
    .await
    .expect("the batch's rows")
}

/// The id of the batch row with this key.
pub async fn id_of(db: &PgPool, batch_short: &str, key: &str) -> Uuid {
    rows_of_batch(db, batch_short).await.into_iter().find(|r| r.2 == key).unwrap_or_else(|| panic!("no row {key} in {batch_short}")).0
}

pub async fn count(db: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).fetch_one(db).await.expect("a count")
}

/// A worker's claim of this very row. Rows claimed before it stay leased until it comes up (so the oldest due row
/// cannot come back first every time), then they are put back. Keep fewer than 50 rows queued (an account's
/// `max_in_flight`).
pub async fn claim_this(t: &TestApp, id: Uuid) -> queue::Claimed {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut held = Vec::new();
    loop {
        match queue::claim(&t.db, &t.state.cfg).await.expect("a claim") {
            Some(c) if c.id == id => {
                for lease in held {
                    let _ = queue::later(&t.db, &lease, Duration::ZERO).await.expect("put back");
                }
                return c;
            }
            Some(c) => held.push(c.lease()),
            None => {
                for lease in held.drain(..) {
                    let _ = queue::later(&t.db, &lease, Duration::ZERO).await.expect("put back");
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        assert!(Instant::now() < deadline, "generation {id} was never claimed");
    }
}

/// A worker claims the row and the provider refuses it: failed with `code` (the hold released).
pub async fn fail_row(t: &TestApp, id: Uuid, code: &str) {
    let c = claim_this(t, id).await;
    assert!(queue::fail(&t.db, &c.lease(), code, "error", "the fake provider said no").await.expect("fail"), "the row was failed");
}

/// A worker claims the row, sends it and the provider finishes it at `cost`: downloading, the hold settled.
pub async fn settle_row(t: &TestApp, id: Uuid, cost: f64) {
    let c = claim_this(t, id).await;
    let files = [OutFile { kind: OutKind::Video, url: "http://fake.invalid/result/0".to_string() }];
    assert!(queue::succeeded(&t.db, &c.lease(), &files, Some(cost)).await.expect("succeeded"), "the row was settled");
}

/// `settle_row`, then the download and the processing: done, with no output files.
pub async fn finish_row(t: &TestApp, id: Uuid, cost: f64) {
    settle_row(t, id, cost).await;
    let c = claim_this(t, id).await;
    assert!(queue::downloaded(&t.db, &c.lease()).await.expect("downloaded"));
    let c = claim_this(t, id).await;
    let f = Finished { width: 720, height: 1280, duration_ms: 5000, has_audio: true, outputs: Vec::new() };
    assert!(queue::finished(&t.db, &c.lease(), &f).await.expect("finished"));
}

/// A worker claims the row and marks it as being sent (state 5), then keeps its lease for an hour, as a worker still
/// sending it would; returns whether the mark took.
pub async fn mark_sent(t: &TestApp, id: Uuid) -> bool {
    let c = claim_this(t, id).await;
    let took = queue::set_state(&t.db, &c.lease(), 5, 0).await.expect("set the state");
    if took {
        assert!(queue::renew(&t.db, &c.lease(), Duration::from_secs(3600)).await.expect("renew"));
    }
    took
}

/// Words no answer to an editor may carry in a key: the shared list (provider, cost, price, ...) and money.
pub const MONEY_WORDS: [&str; 5] = ["usd", "spent", "held", "est_", "amount"];

/// No key of `v`, at any depth, names a provider, a cost, a price or an amount of money.
pub fn assert_no_money(v: &Value) {
    for key in all_keys(v) {
        for bad in FORBIDDEN_KEYS.iter().chain(MONEY_WORDS.iter()) {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {v}");
        }
    }
    let text = v.to_string();
    assert!(!text.contains('$') && !text.contains("revana") && !text.contains("standin"), "{v}");
}

/// Every key of `v` at any depth.
pub fn keys(v: &Value) -> HashSet<String> {
    all_keys(v).into_iter().collect()
}

/// The settled sum in the ledger, by SQL.
pub async fn settled_sum(db: &PgPool) -> f64 {
    sqlx::query_scalar("SELECT COALESCE(sum(amount_usd), 0)::float8 FROM usage_ledger WHERE kind = 'settle'").fetch_one(db).await.expect("the sum")
}

/// Two amounts of money are the same to a millionth (the ledger keeps six decimals).
pub fn same_usd(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}
