//! Helpers for the Drive archive tests (`drive_*.rs`): a server pointed at the fake Google, the account connected
//! through the real device sign-in, finished videos made by hand (no provider and no ffmpeg run), and the archive
//! worked one turn at a time, so no test waits for a loop.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use takes_core::types::Hash128;
use takes_server::drive::{self, Drive};
use takes_server::testutil::{app_with, FakeProvider, StatusCode, TestApp, TestUser};
use uuid::Uuid;

use super::google::{assert_loopback, FakeGoogle};

/// The provider and cost a finished video gets in the database; neither may ever reach Drive.
pub const PROVIDER: &str = "revana";
pub const TASK_ID: &str = "task-never-in-drive";
pub const COST_USD: f64 = 0.42;

/// A server whose Google client and addresses point at a new fake (`more` may change other settings), with a route for
/// `seedance-2.5` to a fake provider no worker calls. No worker runs.
pub async fn drive_app(more: impl FnOnce(&mut takes_server::Config)) -> (TestApp, FakeGoogle) {
    let g = FakeGoogle::start().await;
    let t = app_with(|c| {
        g.configure(c);
        more(c);
        assert_loopback(c);
    })
    .await;
    assert_loopback(&t.state.cfg);
    t.route_to(Arc::new(FakeProvider::new())).await;
    (t, g)
}

/// `drive_app` with the archive account connected (the fake approves the first poll).
pub async fn connected_app(more: impl FnOnce(&mut takes_server::Config)) -> (TestApp, FakeGoogle) {
    let (t, g) = drive_app(more).await;
    connect(&t, None).await.expect("drive connect");
    (t, g)
}

/// `takes-server drive connect [--by]`, its printed lines dropped.
pub async fn connect(t: &TestApp, by: Option<&str>) -> Result<String, String> {
    drive::connect(&t.db, &t.state.cfg, by, &|_| {}).await
}

/// The server's archive (its Google client and locks).
pub fn archive(t: &TestApp) -> Arc<Drive> {
    t.state.drive.clone().expect("the archive is on (a Google client is set)")
}

/// Queues the finished videos, then works due jobs one at a time until none is due; how many turns worked one.
pub async fn archive_due(t: &TestApp) -> usize {
    drive::archive::enqueue(&t.db).await.expect("queue the finished videos");
    let d = archive(t);
    let mut n = 0;
    while drive::archive::work_next(&t.state, &d).await {
        n += 1;
        assert!(n < 50, "the archive keeps finding due work");
    }
    n
}

/// One worker turn; true when a job was due.
pub async fn turn(t: &TestApp) -> bool {
    drive::archive::work_next(&t.state, &archive(t)).await
}

/// A finished video made by hand.
#[derive(Clone, Debug)]
pub struct Video {
    pub id: Uuid,
    pub short: String,
    pub bytes: Vec<u8>,
    pub prompt: String,
}

impl Video {
    pub fn mp4(&self) -> String {
        format!("{}.mp4", self.short)
    }
}

/// A text-mode request of `user` in `project`, finished by hand with `bytes` as its original.
pub async fn finished(t: &TestApp, user: &TestUser, project: &str, prompt: &str, bytes: &[u8]) -> Video {
    finished_with(t, user, project, prompt, &[], bytes).await
}

/// Like `finished`, with references `(role, hash, name)` (each uploaded by `user` before).
pub async fn finished_with(t: &TestApp, user: &TestUser, project: &str, prompt: &str, refs: &[(&str, &str, &str)], bytes: &[u8]) -> Video {
    let refs: Vec<Value> = refs.iter().map(|(role, hash, name)| json!({"role": role, "hash": hash, "name": name})).collect();
    let mode = if refs.is_empty() { "text" } else { "refs" };
    let body = json!({
        "client_key": Uuid::new_v4().simple().to_string(), "project_id": project, "created_at": takes_server::testutil::now_ms(),
        "model": "seedance-2.5", "mode": mode, "prompt": prompt,
        "params": {"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}, "refs": refs,
    });
    let (s, g) = t.submit_body(user, body).await;
    assert_eq!(s, StatusCode::CREATED, "the request: {g}");
    let id: Uuid = g["id"].as_str().expect("an id").parse().expect("a uuid");
    finish(t, id, bytes).await;
    let short: String = sqlx::query_scalar("SELECT short_id FROM generations WHERE id = $1").bind(id).fetch_one(&t.db).await.expect("the short id");
    Video { id, short, bytes: bytes.to_vec(), prompt: prompt.to_string() }
}

/// Marks generation `id` done as the provider would leave it (with a provider, a task id and a cost, which Drive must
/// never get) and puts `bytes` where the server keeps its original, with the `outputs` row.
pub async fn finish(t: &TestApp, id: Uuid, bytes: &[u8]) {
    let path = takes_server::worker::original_path(t.media.path(), id);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the originals folder");
    std::fs::write(&path, bytes).expect("the original");
    sqlx::query(
        "UPDATE generations SET state = 2, progress = 100, provider = $2, provider_task_id = $3, provider_cost_usd = $4,
                submitted_at = now(), finished_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(PROVIDER)
    .bind(TASK_ID)
    .bind(COST_USD)
    .execute(&t.db)
    .await
    .expect("mark the video done");
    sqlx::query("INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes) VALUES ($1, 'original', 0, $2, $3, $4)")
        .bind(id)
        .bind(&Hash128::of(bytes).0[..])
        .bind(path.to_string_lossy().into_owned())
        .bind(bytes.len() as i64)
        .execute(&t.db)
        .await
        .expect("the original's row");
}

/// `n` bytes that differ with `seed`.
pub fn bytes(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(31) ^ (i >> 9) ^ (seed as usize).wrapping_mul(97)) as u8).collect()
}

/// An archive job as the database holds it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Job {
    pub state: i16,
    pub attempt: i32,
    /// Seconds until its next try (negative: due).
    pub wait_s: f64,
    pub last_error: Option<String>,
    pub account_id: Option<Uuid>,
    pub folder_id: Option<String>,
    pub video_id: Option<String>,
    pub prompt_id: Option<String>,
    pub json_id: Option<String>,
    pub refs_done: bool,
    pub indexed: bool,
}

pub async fn job(t: &TestApp, id: Uuid) -> Job {
    sqlx::query_as(
        "SELECT state, attempt, EXTRACT(EPOCH FROM (run_after - now()))::float8 AS wait_s, last_error, account_id, folder_id, video_id, prompt_id,
                json_id, refs_done, indexed_at IS NOT NULL AS indexed
           FROM archive_jobs WHERE generation_id = $1",
    )
    .bind(id)
    .fetch_one(&t.db)
    .await
    .expect("the archive job")
}

/// The job is due now (its wait skipped).
pub async fn make_due(t: &TestApp, id: Uuid) {
    sqlx::query("UPDATE archive_jobs SET run_after = now() - interval '1 second' WHERE generation_id = $1").bind(id).execute(&t.db).await.expect("make the job due");
}

/// What the database says about the archived original.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Archived {
    /// `generations.archived_at` is set (what the app learns).
    pub generation: bool,
    /// `outputs.archived_at` is set.
    pub output: bool,
    /// Both were written by one transaction (`now()` is the same within one).
    pub same_moment: bool,
    pub drive_id: Option<String>,
    pub drive_md5: Option<String>,
    pub removed: bool,
}

pub async fn archived(t: &TestApp, id: Uuid) -> Archived {
    sqlx::query_as(
        "SELECT g.archived_at IS NOT NULL AS generation, o.archived_at IS NOT NULL AS output,
                COALESCE(g.archived_at = o.archived_at, false) AS same_moment, o.drive_id, o.drive_md5, o.removed_at IS NOT NULL AS removed
           FROM generations g JOIN outputs o ON o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0 WHERE g.id = $1",
    )
    .bind(id)
    .fetch_one(&t.db)
    .await
    .expect("the archive columns")
}

/// The audit rows with `action`: (user, subject, detail), oldest first.
pub async fn audits(t: &TestApp, action: &str) -> Vec<(Option<Uuid>, String, Value)> {
    sqlx::query_as("SELECT user_id, subject, detail FROM audit_log WHERE action = $1 ORDER BY id")
        .bind(action)
        .fetch_all(&t.db)
        .await
        .expect("the audit rows")
}

/// Today's (UTC) row of the byte counter: (bytes, warned, refused).
pub async fn today_bytes(t: &TestApp) -> Option<(i64, bool, bool)> {
    sqlx::query_as(
        "SELECT bytes, warned_at IS NOT NULL, refused_at IS NOT NULL FROM drive_daily_bytes WHERE day = (now() AT TIME ZONE 'UTC')::date",
    )
    .fetch_optional(&t.db)
    .await
    .expect("the byte counter")
}

/// The connected account's pause and last problem: (seconds until the pause ends, last_error).
pub async fn pause_of(t: &TestApp) -> (Option<f64>, Option<String>) {
    sqlx::query_as("SELECT EXTRACT(EPOCH FROM (paused_until - now()))::float8, last_error FROM drive_accounts WHERE enabled")
        .fetch_one(&t.db)
        .await
        .expect("the connected account")
}

/// Seconds from now until the next 00:05 UTC.
pub async fn until_0005_utc(t: &TestApp) -> f64 {
    sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (date_trunc('day', now() AT TIME ZONE 'UTC') + interval '1 day 5 minutes') - (now() AT TIME ZONE 'UTC'))::float8",
    )
    .fetch_one(&t.db)
    .await
    .expect("the time until 00:05 UTC")
}

/// `GET /v1/changes?after=<after>` as `u`, checked to be a 200.
pub async fn changes(t: &TestApp, u: &TestUser, after: i64) -> Value {
    let (s, body) = t.get(Some(&u.token), &format!("/v1/changes?after={after}")).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body
}

/// The highest `seq` so far (a cursor before what comes next).
pub async fn cursor(t: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT last_value FROM change_seq").fetch_one(&t.db).await.expect("the change sequence")
}

/// Every place in the database (`table.column`) whose cell holds `needle`, as text or, for a byte column, as its raw
/// bytes. Never prints the needle.
pub async fn where_in_db(t: &TestApp, needle: &str) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar("SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' ORDER BY 1")
        .fetch_all(&t.db)
        .await
        .expect("the tables");
    let mut hits = Vec::new();
    for table in tables {
        let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(x) FROM \"{table}\" x")))
            .fetch_all(&t.db)
            .await
            .expect("the rows");
        for row in rows {
            let Value::Object(cells) = row else { continue };
            for (column, cell) in cells {
                let text = cell.to_string();
                let raw = cell.as_str().and_then(|s| s.strip_prefix("\\x")).and_then(hex_bytes);
                let in_raw = raw.is_some_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()));
                if text.contains(needle) || in_raw {
                    hits.push(format!("{table}.{column}"));
                }
            }
        }
    }
    hits
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0).then_some(())?;
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Collects every log line written on this thread while it lives (a `#[tokio::test]` runs the server, its workers and
/// the fake on that one thread): everything at debug and the server's own trace lines.
pub struct Logs {
    buf: Arc<Mutex<Vec<u8>>>,
    _guard: tracing::subscriber::DefaultGuard,
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the log buffer").extend_from_slice(b);
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logs {
    pub fn capture() -> Logs {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_env_filter(tracing_subscriber::EnvFilter::new("debug,takes_server=trace"))
            .with_writer(move || LogWriter(writer.clone()))
            .finish();
        Logs { buf, _guard: tracing::subscriber::set_default(subscriber) }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.buf.lock().expect("the log buffer")).into_owned()
    }
}

/// Fails (without printing any of them) when `hay` holds one of `secrets`; `what` names the place.
pub fn assert_no_secret(hay: &str, secrets: &[(&str, &str)], what: &str) {
    for (name, secret) in secrets {
        assert!(!secret.is_empty(), "the {name} to look for is empty");
        assert!(!hay.contains(secret), "the {name} is in {what}");
    }
}
