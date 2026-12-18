//! The harness of the command line's tests: the real `takes` binary run against a test server (`TestApp`) with
//! `TAKES_SERVER` + `TAKES_TOKEN`, in a working folder of its own, with an empty settings folder (`TAKES_CONFIG_DIR`)
//! and a keychain service name of its own (`TAKES_KEYCHAIN_SERVICE`), so it never touches anybody's real settings or
//! the real `takes-cli` keychain entries.
#![allow(dead_code)]

pub use takes_server::testutil::*;

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use sqlx::PgPool;
use takes_server::queue;
use uuid::Uuid;

pub const TAKES: &str = env!("CARGO_BIN_EXE_takes");

/// What one run of `takes` did.
#[derive(Debug)]
pub struct Out {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Out {
    /// Exit 0 and nothing on stderr: the reply.
    pub fn ok(&self) -> &str {
        assert!(self.code == 0 && self.err.is_empty(), "{self:#?}");
        &self.out
    }

    pub fn lines(&self) -> Vec<&str> {
        self.out.lines().collect()
    }

    /// Exit 1, nothing on stdout, exactly one line on stderr that starts with `error: `: that line without the prefix.
    pub fn error(&self) -> &str {
        assert_eq!(self.code, 1, "{self:#?}");
        assert!(self.out.is_empty(), "nothing on stdout: {self:#?}");
        let line = self.err.strip_suffix('\n').unwrap_or(&self.err);
        assert!(!line.is_empty() && !line.contains('\n'), "one line: {self:#?}");
        line.strip_prefix("error: ").unwrap_or_else(|| panic!("the line starts with `error: `: {self:#?}"))
    }
}

/// A test server with the stand-in routed (workers off until `t.start_workers()`), and the folders `takes` runs in.
pub struct Takes {
    pub t: TestApp,
    pub work: tempfile::TempDir,
    pub config: tempfile::TempDir,
    /// `takes-cli-test-<32 hex>`: only the sign-in test writes under it, and it removes what it wrote.
    pub keychain_service: String,
}

impl Takes {
    pub async fn new() -> Takes {
        Takes::with(|_| {}).await
    }

    pub async fn with(configure: impl FnOnce(&mut takes_server::Config)) -> Takes {
        let mut t = app_with(configure).await;
        t.with_standin(50).await;
        let work = tempfile::Builder::new().prefix("takes cli ").tempdir().expect("a working folder");
        let config = tempfile::Builder::new().prefix("takes cli settings ").tempdir().expect("a settings folder");
        Takes { t, work, config, keychain_service: format!("takes-cli-test-{}", Uuid::new_v4().simple()) }
    }

    /// `takes <args>` with `token` against the test server.
    pub async fn run(&self, token: &str, args: &[&str]) -> Out {
        let base = self.t.base.clone();
        self.run_with(Some(token), Some(&base), args, &[]).await
    }

    /// `run` with more environment variables.
    pub async fn run_env(&self, token: &str, args: &[&str], env: &[(&str, &str)]) -> Out {
        let base = self.t.base.clone();
        self.run_with(Some(token), Some(&base), args, env).await
    }

    /// `takes <args>` with exactly this `TAKES_TOKEN` and `TAKES_SERVER` (either may be left unset). Asserts that the
    /// token is printed nowhere.
    pub async fn run_with(&self, token: Option<&str>, server: Option<&str>, args: &[&str], env: &[(&str, &str)]) -> Out {
        let mut cmd = tokio::process::Command::new(TAKES);
        cmd.args(args)
            .current_dir(self.work.path())
            .env("TAKES_CONFIG_DIR", self.config.path())
            .env("TAKES_KEYCHAIN_SERVICE", &self.keychain_service)
            .env_remove("TAKES_TOKEN")
            .env_remove("TAKES_SERVER")
            .env_remove("TAKES_PASSWORD")
            .env_remove("TAKES_FFMPEG")
            .env_remove("TAKES_FFPROBE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(t) = token {
            cmd.env("TAKES_TOKEN", t);
        }
        if let Some(s) = server {
            cmd.env("TAKES_SERVER", s);
        }
        for (k, v) in env {
            cmd.env(k, v);
        }
        let output = tokio::time::timeout(Duration::from_secs(600), cmd.output()).await.expect("takes ends within 10 minutes").expect("takes runs");
        let out = Out {
            code: output.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        };
        if let Some(t) = token.filter(|t| t.len() >= 16) {
            // the message must not show the output: it would carry the token
            assert!(!out.out.contains(t), "takes {args:?} printed the token on stdout");
            assert!(!out.err.contains(t), "takes {args:?} printed the token on stderr");
        }
        out
    }

    pub fn file(&self, rel: &str) -> PathBuf {
        self.work.path().join(rel)
    }

    /// The absolute form of a path in the working folder, as `takes` prints it.
    pub fn abs(&self, rel: &str) -> PathBuf {
        std::path::absolute(self.file(rel)).expect("an absolute path")
    }

    pub fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        let path = self.file(rel);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("make the folder");
        std::fs::write(path, bytes).expect("write the file");
    }
}

/// A new agent token of `user`: (the token, its short id).
pub async fn agent_token(t: &TestApp, user: &TestUser) -> (String, String) {
    let (s, v) = t.post(Some(&user.token), "/v1/agent-tokens", json!({"name": "claude"})).await;
    assert_eq!(s, StatusCode::CREATED, "making an agent token: {v}");
    (v["token"].as_str().expect("the token").to_string(), v["short"].as_str().expect("the short id").to_string())
}

/// A batch row of mode text, 5 s at 480p.
pub fn row(key: &str, prompt: &str) -> Value {
    json!({"key": key, "prompt": prompt, "params": {"duration": 5, "resolution": "480p", "aspect_ratio": "9:16"}})
}

/// `POST /v1/batches` through the API.
pub async fn send_batch(t: &TestApp, token: &str, project: &str, name: &str, rows: &[Value]) -> Value {
    let (s, v) = t.post(Some(token), "/v1/batches", json!({"project_id": project, "name": name, "rows": rows})).await;
    assert!(s == StatusCode::CREATED || s == StatusCode::OK, "{s} {v}");
    v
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

pub async fn id_of(db: &PgPool, batch_short: &str, key: &str) -> Uuid {
    rows_of_batch(db, batch_short).await.into_iter().find(|r| r.2 == key).unwrap_or_else(|| panic!("no row {key} in {batch_short}")).0
}

pub async fn count(db: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).fetch_one(db).await.expect("a count")
}

/// A worker's claim of this very row (rows claimed before it stay leased until it comes up, then are put back).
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
    assert!(queue::fail(&t.db, &c.lease(), code, "error", "the fake provider said no").await.expect("fail"));
}

/// A worker claims the row and marks it as being sent, keeping its lease for an hour.
pub async fn mark_sent(t: &TestApp, id: Uuid) {
    let c = claim_this(t, id).await;
    assert!(queue::set_state(&t.db, &c.lease(), 5, 0).await.expect("set the state"));
    assert!(queue::renew(&t.db, &c.lease(), Duration::from_secs(3600)).await.expect("renew"));
}

/// A settled amount for the generation, now: a hold and its settle, as the ledger writes them.
pub async fn settled(t: &TestApp, id: Uuid, amount: f64) {
    sqlx::query(
        "WITH g AS (SELECT id, user_id, project_id, provider, model, actor FROM generations WHERE id = $1),
              h AS (INSERT INTO usage_ledger (kind, generation_id, user_id, project_id, provider, model, actor, amount_usd)
                    SELECT 'hold', id, user_id, project_id, provider, model, actor, $2::float8::numeric FROM g RETURNING id)
         INSERT INTO usage_ledger (kind, hold_id, generation_id, user_id, project_id, provider, model, actor, amount_usd)
         SELECT 'settle', h.id, g.id, g.user_id, g.project_id, g.provider, g.model, g.actor, $2::float8::numeric FROM g, h",
    )
    .bind(id)
    .bind(amount)
    .execute(&t.db)
    .await
    .expect("a settled amount");
}

/// A manifest of text rows `<prefix>1` .. `<prefix>n` with a header naming the batch.
pub fn text_manifest(batch: &str, prefix: &str, n: usize) -> String {
    let mut text = format!("{{\"batch\": \"{batch}\", \"duration\": 5, \"ratio\": \"9:16\"}}\n");
    for i in 1..=n {
        text.push_str(&format!("{{\"key\": \"{prefix}{i}\", \"prompt\": \"Shot {i}: a slow push in.\"}}\n"));
    }
    text
}

/// The batch id at the start of a submit or retry reply (`b42 n=..`).
pub fn batch_of(reply: &str) -> String {
    reply.split_whitespace().next().expect("a reply").to_string()
}
