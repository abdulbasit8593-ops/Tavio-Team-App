use crate::schema::{Db, DbError};
use std::path::Path;
use std::sync::{Mutex, TryLockError};

/// One writer and a few read-only connections, each behind its own mutex, so reads never wait for a write (WAL).
pub struct DbPool {
    writer: Mutex<Db>,
    readers: Vec<Mutex<Db>>,
}

// A closure that panicked must not lock everyone out: the connection itself is still sound, so poison is ignored.
impl DbPool {
    /// Opens (and migrates) the writer first, then `readers` read-only connections (at least one).
    pub fn open(path: &Path, readers: usize) -> Result<DbPool, DbError> {
        let writer = Mutex::new(Db::open(path)?);
        let readers = (0..readers.max(1)).map(|_| Db::open_read_only(path).map(Mutex::new)).collect::<Result<_, _>>()?;
        Ok(DbPool { writer, readers })
    }

    /// Runs on the first free reader, else waits for reader 0.
    pub fn read<T>(&self, f: impl FnOnce(&Db) -> Result<T, DbError>) -> Result<T, DbError> {
        for m in &self.readers {
            match m.try_lock() {
                Ok(db) => return f(&db),
                Err(TryLockError::Poisoned(e)) => return f(&e.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
        }
        f(&self.readers[0].lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn write<T>(&self, f: impl FnOnce(&mut Db) -> Result<T, DbError>) -> Result<T, DbError> {
        f(&mut self.writer.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
