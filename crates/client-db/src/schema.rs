use rusqlite::{Connection, OpenFlags};
use std::fmt;
use std::path::Path;

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    Other(String),
    /// A sentence for the editor.
    Invalid(&'static str),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "sqlite error: {e}"),
            DbError::Other(s) => write!(f, "{s}"),
            DbError::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for DbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DbError::Sql(e) => Some(e),
            DbError::Other(_) | DbError::Invalid(_) => None,
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sql(e)
    }
}

/// Ordered migrations; the level reached is stored in `PRAGMA user_version`.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_phase2.sql"),
    include_str!("../migrations/0003_sync.sql"),
    include_str!("../migrations/0004_outbox_spacing.sql"),
    // a database's level is its position in this list, so a file's number is the level it brings
    include_str!("../migrations/0005_drive.sql"),
    include_str!("../migrations/0006_cancel_pending.sql"),
    include_str!("../migrations/0007_short_id.sql"),
    include_str!("../migrations/0008_removed.sql"),
    // 0009 belongs to the project page (branch `v2`) and goes on the line above this one when the branches meet; until
    // then this file brings level 9 here, not 10
    include_str!("../migrations/0010_project_owner.sql"),
    // sharing a project (the tenth entry: it brings level 10)
    include_str!("../migrations/0011_sharing.sql"),
    // making on the laptop: where the full file of a take is (the eleventh entry: it brings level 11)
    include_str!("../migrations/0012_laptop_files.sql"),
    // each person's own Google Drive: where a take is in Drive, and this laptop's sends (the twelfth entry: level 12)
    include_str!("../migrations/0013_own_drive.sql"),
    // one company Google Drive: whether a take's Drive link opens for everyone, and how long an upload link is good
    // (the thirteenth entry: level 13)
    include_str!("../migrations/0014_company_drive.sql"),
    // Google Flow, round two: Flow's own ids of a take, and its bigger files (the fourteenth entry: level 14)
    include_str!("../migrations/0015_flow_bigger.sql"),
];

pub struct Db {
    pub(crate) conn: Connection,
}

impl Db {
    /// Creates the file if needed; WAL, foreign keys on, synchronous NORMAL; migrates.
    pub fn open(path: &Path) -> Result<Db, DbError> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::finish(conn)
    }

    /// A read-only connection to a database that is already migrated; it cannot write and never migrates.
    pub fn open_read_only(path: &Path) -> Result<Db, DbError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Db { conn })
    }

    pub fn open_in_memory() -> Result<Db, DbError> {
        Self::finish(Connection::open_in_memory()?)
    }

    fn finish(mut conn: Connection) -> Result<Db, DbError> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        migrate(&mut conn)?;
        Ok(Db { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

fn migrate(conn: &mut Connection) -> Result<(), DbError> {
    let current = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if current > MIGRATIONS.len() {
        return Err(DbError::Other(format!(
            "database is at migration {current}, this build knows {}",
            MIGRATIONS.len()
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
