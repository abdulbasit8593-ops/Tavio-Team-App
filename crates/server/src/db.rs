//! The Postgres pool and the embedded migrations.

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// The embedded migrations, in order (the test harness runs a prefix of them to test an upgrade).
pub fn migrator() -> &'static sqlx::migrate::Migrator {
    &MIGRATOR
}

/// The longest a request waits for a database connection before it fails with a 5xx. sqlx's default (30 s) is as long
/// as the app waits for an answer (`ANSWER_TIMEOUT`), so with the database down the app gave up first and said
/// "Offline" instead of "Server trouble"; a third of it leaves the answer well inside the app's wait.
pub const DB_WAIT: Duration = Duration::from_secs(10);

/// A pool of 10 connections with every migration applied.
pub async fn connect(database_url: &str) -> Result<PgPool, String> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(DB_WAIT)
        .connect(database_url)
        .await
        .map_err(|e| format!("could not connect to the database: {e}"))?;
    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| format!("could not migrate the database: {e}"))?;
    Ok(pool)
}
