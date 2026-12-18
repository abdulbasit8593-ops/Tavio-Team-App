//! "Send to Drive" (`app-core/src/drive.rs`): what this laptop sends, and has sent, to the team's Google Drive.
//! A send is a row of `drive_sends` (one per project: the last one the person started) and its files are rows of
//! `drive_files`. Nothing here holds a Google sign-in. The one thing of Google's kept here is the one-time upload
//! link of a file that is on its way (the team server asked Google for it), so its pieces go on after a restart.

use crate::schema::{Db, DbError};
use rusqlite::{params, OptionalExtension};
use takes_core::types::Status;

/// A send runs (also across a restart of the app).
pub const SEND_RUNNING: i64 = 0;
/// The person pressed Stop.
pub const SEND_STOPPED: i64 = 1;
pub const SEND_FINISHED: i64 = 2;
/// It could not go on; `DriveSend.error` says why.
pub const SEND_FAILED: i64 = 3;

/// A file waits or is being sent.
pub const FILE_WAITING: i64 = 0;
/// It is in Drive and the team server knows.
pub const FILE_DONE: i64 = 1;
/// It was moved or deleted on this laptop: skipped.
pub const FILE_SKIPPED: i64 = 2;

/// A finished take of this person in a project whose full file this laptop has a place for.
#[derive(Clone, Debug)]
pub struct DriveTake {
    pub id: i64,
    /// The file the row is marked downloaded with (it may have been moved or deleted since).
    pub path: String,
    /// The team server already says the file is in Drive.
    pub in_drive: bool,
    /// Drive has the whole file from a send that ended before the team server was told: nothing of it has to be
    /// sent again, only told.
    pub whole: bool,
}

/// The send of one project.
#[derive(Clone, Debug)]
pub struct DriveSend {
    pub project_id: i64,
    pub batch: i64,
    pub state: i64,
    pub error: Option<String>,
}

/// One file of a send.
#[derive(Clone, Debug)]
pub struct DriveFile {
    pub generation_id: i64,
    /// The team server's id of the take.
    pub server_id: Option<String>,
    pub state: i64,
    pub path: String,
    pub name: String,
    pub bytes: i64,
    /// The one-time upload link of the file while it is on its way, and until when Google keeps it (Unix seconds).
    pub session: Option<String>,
    pub session_until: i64,
    pub sent: i64,
    /// Google's id of the file once it has all of it.
    pub drive_id: Option<String>,
}

/// A file to put into a send: `gone` when it is no longer where it was saved.
#[derive(Clone, Debug)]
pub struct NewDriveFile {
    pub generation_id: i64,
    pub path: String,
    pub name: String,
    pub bytes: i64,
    pub gone: bool,
}

fn send_of(r: &rusqlite::Row) -> rusqlite::Result<DriveSend> {
    Ok(DriveSend { project_id: r.get(0)?, batch: r.get(1)?, state: r.get(2)?, error: r.get(3)? })
}

const SEND_COLUMNS: &str = "project_id, batch, state, error";

impl Db {
    /// This person's own finished takes of the project that are in the gallery and have a full file recorded on
    /// this laptop, the oldest first.
    pub fn drive_takes(&self, project_id: i64) -> Result<Vec<DriveTake>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, download_path, drive_link IS NOT NULL,
                    EXISTS (SELECT 1 FROM drive_files f WHERE f.generation_id = generations.id AND f.drive_id IS NOT NULL)
               FROM generations
              WHERE project_id = ?1 AND state = ?2 AND removed = 0 AND downloaded = 1 AND download_path IS NOT NULL AND server_id IS NOT NULL
                AND (made_by IS NULL
                  OR made_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), made_by))
              ORDER BY created_at, id",
        )?;
        let takes = st
            .query_map(params![project_id, Status::Done as u8], |r| Ok(DriveTake { id: r.get(0)?, path: r.get(1)?, in_drive: r.get(2)?, whole: r.get(3)? }))?
            .collect::<Result<_, _>>()?;
        Ok(takes)
    }

    /// The project's name and the team server's id of it.
    pub fn drive_project(&self, project_id: i64) -> Result<Option<(String, Option<String>)>, DbError> {
        Ok(self.conn.prepare_cached("SELECT name, server_id FROM projects WHERE id = ?1")?.query_row([project_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// The send of a project, when the person ever started one.
    pub fn drive_send(&self, project_id: i64) -> Result<Option<DriveSend>, DbError> {
        Ok(self.conn.prepare_cached(&format!("SELECT {SEND_COLUMNS} FROM drive_sends WHERE project_id = ?1"))?.query_row([project_id], send_of).optional()?)
    }

    /// The send that runs, the one started first.
    pub fn drive_running(&self) -> Result<Option<DriveSend>, DbError> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {SEND_COLUMNS} FROM drive_sends WHERE state = {SEND_RUNNING} ORDER BY batch, project_id LIMIT 1"))?
            .query_row([], send_of)
            .optional()?)
    }

    /// Starts a send of the project with these files, as `batch`. A file that was already on its way (the same file,
    /// the same size) keeps its upload, so its pieces go on; one Drive already has whole keeps that.
    pub fn drive_start(&mut self, project_id: i64, batch: i64, files: &[NewDriveFile]) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        {
            let mut put = tx.prepare_cached(
                "INSERT INTO drive_files(generation_id, project_id, batch, state, path, name, bytes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(generation_id) DO UPDATE SET project_id = excluded.project_id, batch = excluded.batch, state = excluded.state,
                   session = CASE WHEN drive_files.path = excluded.path AND drive_files.bytes = excluded.bytes THEN drive_files.session END,
                   sent = CASE WHEN drive_files.path = excluded.path AND drive_files.bytes = excluded.bytes THEN drive_files.sent ELSE 0 END,
                   path = excluded.path, name = excluded.name, bytes = excluded.bytes",
            )?;
            for f in files {
                put.execute(params![f.generation_id, project_id, batch, if f.gone { FILE_SKIPPED } else { FILE_WAITING }, f.path, f.name, f.bytes])?;
            }
            tx.prepare_cached(
                "INSERT INTO drive_sends(project_id, batch, state) VALUES (?1, ?2, ?3)
                 ON CONFLICT(project_id) DO UPDATE SET batch = excluded.batch, state = excluded.state, error = NULL",
            )?
            .execute(params![project_id, batch, SEND_RUNNING])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The files of one send, in the order they are sent.
    pub fn drive_files(&self, project_id: i64, batch: i64) -> Result<Vec<DriveFile>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT f.generation_id, g.server_id, f.state, f.path, f.name, f.bytes, f.session, f.session_until, f.sent, f.drive_id
               FROM drive_files f JOIN generations g ON g.id = f.generation_id
              WHERE f.project_id = ?1 AND f.batch = ?2 ORDER BY g.created_at, f.generation_id",
        )?;
        let files = st
            .query_map(params![project_id, batch], |r| {
                Ok(DriveFile {
                    generation_id: r.get(0)?,
                    server_id: r.get(1)?,
                    state: r.get(2)?,
                    path: r.get(3)?,
                    name: r.get(4)?,
                    bytes: r.get(5)?,
                    session: r.get(6)?,
                    session_until: r.get(7)?,
                    sent: r.get(8)?,
                    drive_id: r.get(9)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(files)
    }

    /// The send's state changes; only while it is still the send `batch` (a newer press started another).
    pub fn drive_set_state(&self, project_id: i64, batch: i64, state: i64, error: Option<&str>) -> Result<bool, DbError> {
        Ok(self.conn.prepare_cached("UPDATE drive_sends SET state = ?3, error = ?4 WHERE project_id = ?1 AND batch = ?2")?.execute(params![project_id, batch, state, error])? > 0)
    }

    /// Stop: a send that runs is marked stopped. False when none runs.
    pub fn drive_stop(&self, project_id: i64) -> Result<bool, DbError> {
        Ok(self
            .conn
            .prepare_cached(&format!("UPDATE drive_sends SET state = {SEND_STOPPED} WHERE project_id = ?1 AND state = {SEND_RUNNING}"))?
            .execute([project_id])?
            > 0)
    }

    /// The file's upload link (`None`: it has none any more, and the next try asks for a new one), until when Google
    /// keeps it, and how many bytes Google has confirmed.
    pub fn drive_file_session(&self, generation_id: i64, session: Option<&str>, until: i64, sent: i64) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE drive_files SET session = ?2, session_until = ?3, sent = ?4 WHERE generation_id = ?1")?
            .execute(params![generation_id, session, until, sent])?;
        Ok(())
    }

    /// Google has confirmed `sent` bytes of the file.
    pub fn drive_file_sent_so_far(&self, generation_id: i64, sent: i64) -> Result<(), DbError> {
        self.conn.prepare_cached("UPDATE drive_files SET sent = ?2 WHERE generation_id = ?1")?.execute(params![generation_id, sent])?;
        Ok(())
    }

    /// Google has the whole file, as `drive_id`; its upload link is of no use any more.
    pub fn drive_file_sent(&self, generation_id: i64, drive_id: &str) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE drive_files SET drive_id = ?2, session = NULL, session_until = 0, sent = bytes WHERE generation_id = ?1")?
            .execute(params![generation_id, drive_id])?;
        Ok(())
    }

    /// The team server checked the file at Google and recorded it: the file is done, and the take's own row says "In
    /// Drive" at once (the server's next change says the same). `link` opens it in a browser; `open`: for anyone who
    /// has the link. Returns the take's project.
    pub fn drive_file_told(&self, generation_id: i64, link: &str, open: bool) -> Result<Option<i64>, DbError> {
        self.conn
            .prepare_cached(&format!("UPDATE drive_files SET state = {FILE_DONE}, told = 1, link = NULLIF(?2, ''), session = NULL, sent = bytes WHERE generation_id = ?1"))?
            .execute(params![generation_id, link])?;
        Ok(self
            .conn
            .prepare_cached("UPDATE generations SET drive_link = ?2, drive_open = ?3 WHERE id = ?1 AND ?2 <> '' RETURNING project_id")?
            .query_row(params![generation_id, link, open], |r| r.get(0))
            .optional()?)
    }

    /// The team server refused the file this laptop named for the take: nothing of that upload is kept, and the next
    /// send starts the file again.
    pub fn drive_file_reset(&self, generation_id: i64) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE drive_files SET drive_id = NULL, link = NULL, session = NULL, session_until = 0, sent = 0 WHERE generation_id = ?1")?
            .execute([generation_id])?;
        Ok(())
    }

    /// The file is no longer where it was saved: it is skipped and named at the end.
    pub fn drive_file_skip(&self, generation_id: i64) -> Result<(), DbError> {
        self.conn.prepare_cached(&format!("UPDATE drive_files SET state = {FILE_SKIPPED} WHERE generation_id = ?1"))?.execute([generation_id])?;
        Ok(())
    }
}
