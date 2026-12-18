use crate::rows::hash_hex;
use crate::schema::{Db, DbError};
use rusqlite::params;
use serde::Serialize;
use takes_core::types::Status;

#[derive(Clone, Debug, Serialize)]
pub struct ProjectCard {
    pub id: i64,
    pub name: String,
    pub archived: bool,
    /// When the project was made, in Unix milliseconds (every other time here is Unix seconds).
    pub created_at: i64,
    /// False for a project someone else made and shared with this person.
    pub mine: bool,
    /// Who made the project, when the team server said so.
    pub owner_name: Option<String>,
    /// What this person may do in the project: `edit`, or `view` (a project shared "can view").
    pub access: String,
    /// How many other people the project is shared with.
    pub shared_with: i64,
    pub opened_at: i64,
    pub count: i64,
    pub last_created_at: Option<i64>,
    /// Queued and running videos.
    pub running: i64,
    /// Poster hashes of the 4 newest done videos that have one.
    pub covers: Vec<String>,
    /// The project's folder in the team's Google Drive (one entry at most, once a file of it was sent), as the team
    /// server says them.
    pub drive: Vec<DriveFolder>,
}

/// A project's folder in the team's Google Drive.
#[derive(Clone, Debug, Serialize)]
pub struct DriveFolder {
    /// Whose Drive it is in.
    pub by_name: String,
    /// The folder is the signed-in person's own.
    pub mine: bool,
    /// The address that opens it in a browser.
    pub link: String,
    /// Its owner let anyone with the link open it.
    pub anyone: bool,
}

/// The folders as the server's JSON list keeps them (`[{by, by_name, link, anyone}]`); `me` is the signed-in person.
fn folders_of(json: Option<String>, me: Option<String>) -> Vec<DriveFolder> {
    let list: Vec<serde_json::Value> = json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    list.iter()
        .filter_map(|f| {
            let text = |k: &str| f.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let link = text("link");
            (!link.is_empty()).then(|| DriveFolder {
                by_name: text("by_name"),
                mine: me.as_deref().is_some_and(|me| me == text("by")),
                link,
                anyone: f.get("anyone").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

const NAME_EMPTY: &str = "Give the project a name.";
const NAME_LONG: &str = "A project name can have up to 60 characters.";
const NAME_TAKEN: &str = "You already have a project with that name.";

/// The name trimmed; 1 to 60 characters.
pub fn clean_name(raw: &str) -> Result<String, DbError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(DbError::Invalid(NAME_EMPTY));
    }
    if name.chars().count() > 60 {
        return Err(DbError::Invalid(NAME_LONG));
    }
    Ok(name.to_string())
}

/// A project is the editor's own unless the server named someone else as its maker. The signed-in person's id is the
/// part after `|` of the account this database is bound to (`sync_state.account`, `<server origin>|<user id>`).
const CARD_SELECT: &str = "SELECT p.id, p.name, p.archived, p.opened_at,
       (SELECT COUNT(*) FROM generations g WHERE g.project_id = p.id AND g.removed = 0),
       (SELECT MAX(created_at) FROM generations g WHERE g.project_id = p.id AND g.removed = 0),
       (SELECT COUNT(*) FROM generations g WHERE g.project_id = p.id AND g.removed = 0 AND g.state IN (0, 1, 5, 6, 7)),
       p.created_at * 1000,
       p.created_by IS NULL
         OR p.created_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), p.created_by),
       p.owner_name, COALESCE(p.access, 'edit'), p.shared_with,
       p.drive, (SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account')
     FROM projects p";

fn card_of(r: &rusqlite::Row) -> rusqlite::Result<ProjectCard> {
    Ok(ProjectCard {
        id: r.get(0)?,
        name: r.get(1)?,
        archived: r.get(2)?,
        opened_at: r.get(3)?,
        count: r.get(4)?,
        last_created_at: r.get(5)?,
        running: r.get(6)?,
        created_at: r.get(7)?,
        mine: r.get(8)?,
        owner_name: r.get(9)?,
        access: r.get(10)?,
        shared_with: r.get(11)?,
        covers: Vec::new(),
        drive: folders_of(r.get(12)?, r.get(13)?),
    })
}

impl Db {
    fn fill_covers(&self, cards: &mut [ProjectCard]) -> Result<(), DbError> {
        let mut cov = self.conn.prepare_cached(
            "SELECT poster_hash FROM generations
             WHERE project_id = ?1 AND state = ?2 AND poster_hash IS NOT NULL AND removed = 0
             ORDER BY created_at DESC, id DESC LIMIT 4",
        )?;
        for c in cards {
            c.covers = cov
                .query_map(params![c.id, Status::Done as u8], |r| r.get::<_, Option<Vec<u8>>>(0))?
                .filter_map(|h| h.map(hash_hex).transpose())
                .collect::<Result<_, _>>()?;
        }
        Ok(())
    }

    /// Projects (archived or not), most recently opened first.
    pub fn list_projects(&self, archived: bool) -> Result<Vec<ProjectCard>, DbError> {
        let mut st = self
            .conn
            .prepare_cached(&format!("{CARD_SELECT} WHERE p.archived = ?1 AND p.gone = 0 ORDER BY p.opened_at DESC, p.id DESC"))?;
        let mut cards = st
            .query_map(params![archived], card_of)?
            .collect::<Result<Vec<_>, _>>()?;
        self.fill_covers(&mut cards)?;
        Ok(cards)
    }

    pub fn project_card(&self, id: i64) -> Result<Option<ProjectCard>, DbError> {
        // a project that is no longer shared with this person is not there for the app
        let mut st = self.conn.prepare_cached(&format!("{CARD_SELECT} WHERE p.id = ?1 AND p.gone = 0"))?;
        let mut cards = st
            .query_map(params![id], card_of)?
            .collect::<Result<Vec<_>, _>>()?;
        self.fill_covers(&mut cards)?;
        Ok(cards.pop())
    }

    /// The cleaned name, unless another project of this person's own (archived or not) already has it, whatever the
    /// case. A project someone else shared may have the same name.
    fn free_name(&self, raw: &str, own_id: Option<i64>) -> Result<String, DbError> {
        let name = clean_name(raw)?;
        let wanted = name.to_lowercase();
        let mut st = self.conn.prepare_cached(
            "SELECT p.id, p.name FROM projects p
              WHERE p.gone = 0
                AND (p.created_by IS NULL
                  OR p.created_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), p.created_by))",
        )?;
        let taken = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|(id, n)| Some(id) != own_id && n.to_lowercase() == wanted);
        if taken {
            return Err(DbError::Invalid(NAME_TAKEN));
        }
        Ok(name)
    }

    pub fn create_project(&self, name: &str, now: i64) -> Result<i64, DbError> {
        let name = self.free_name(name, None)?;
        self.conn.execute(
            "INSERT INTO projects(name, archived, created_at, opened_at) VALUES (?1, 0, ?2, ?2)",
            params![name, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<(), DbError> {
        let name = self.free_name(name, Some(id))?;
        self.conn.execute("UPDATE projects SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn set_project_archived(&self, id: i64, archived: bool) -> Result<(), DbError> {
        self.conn.execute("UPDATE projects SET archived = ?2 WHERE id = ?1", params![id, archived])?;
        Ok(())
    }

    /// `opened_at = now`.
    pub fn touch_project(&self, id: i64, now: i64) -> Result<(), DbError> {
        self.conn.execute("UPDATE projects SET opened_at = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }
}
