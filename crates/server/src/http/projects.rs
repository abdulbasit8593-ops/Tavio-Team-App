//! Making, renaming and archiving projects. A project's name, its members and each member's archive flag
//! are what a laptop sees; the videos in it are each editor's own.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use sqlx::{PgExecutor, PgPool};
use takes_core::wire::{NewProjectBody, PatchProjectBody, ProjectView};
use uuid::Uuid;

use crate::auth::{audit_by, Auth, Role};
use crate::error::ApiError;
use crate::AppState;

/// Class id of the per-maker lock taken with `pg_advisory_xact_lock(int4, int4)`. That form is a different key
/// space from the one-number form the `seq` trigger (7461001) and the sign-in count (`hashtext`) use.
const NAME_LOCK_CLASS: i32 = 6_000_001;

/// The one-number lock the `seq` trigger takes for every synced row (0001_init.sql). A transaction that may write more
/// than one synced row takes it before any row lock (Q15), so row locks and this lock always come in the same order.
pub(crate) const SEQ_LOCK: i64 = 7_461_001;

const NAME_EMPTY: &str = "Give the project a name.";
const NAME_LONG: &str = "A project name can have up to 60 characters.";

/// The name trimmed; 1 to 60 characters. The same sentences as `clean_name` in `takes-client-db`.
pub fn clean_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_name", NAME_EMPTY));
    }
    if name.chars().count() > 60 {
        return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_name", NAME_LONG));
    }
    Ok(name.to_string())
}

pub fn not_member() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "not_member", "You are not a member of that project.")
}

pub fn not_owner() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "not_owner", "Only the person who made this project can rename it.")
}

fn name_taken(id: Uuid) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "name_taken", "You already have a project with that name.").with("id", id.to_string())
}

/// 404 when there is no such project, 403 `not_member` when `user` is not in it.
pub async fn require_member(db: impl PgExecutor<'_>, project: Uuid, user: Uuid) -> Result<(), ApiError> {
    let row: Option<bool> = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = p.id AND m.user_id = $2) FROM projects p WHERE p.id = $1",
    )
    .bind(project)
    .bind(user)
    .fetch_optional(db)
    .await?;
    match row {
        None => Err(ApiError::not_found()),
        Some(false) => Err(not_member()),
        Some(true) => Ok(()),
    }
}

/// 403 `view_only` when `user` may only look at the project (the sentence names its maker); 404 and `not_member` as
/// `require_member`. Everything that makes something in a project asks this.
pub async fn require_editor(db: &PgPool, project: Uuid, user: Uuid) -> Result<(), ApiError> {
    let row: Option<(Option<String>, String)> = sqlx::query_as(
        "SELECT (SELECT m.access FROM project_members m WHERE m.project_id = p.id AND m.user_id = $2), u.name
           FROM projects p JOIN users u ON u.id = p.created_by WHERE p.id = $1",
    )
    .bind(project)
    .bind(user)
    .fetch_optional(db)
    .await?;
    match row {
        None => Err(ApiError::not_found()),
        Some((None, _)) => Err(not_member()),
        Some((Some(access), maker)) if access == "view" => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "view_only",
            format!("You can look at this project, but not make things in it. Ask {maker} to let you edit it."),
        )),
        Some(_) => Ok(()),
    }
}

/// The columns of a `ProjectView` for the member `m`: the member's archive flag and access, the later of the
/// project's and the membership's `seq`, who made it, the number the share was made with, how many other people
/// are in it, and its folder in the team's Google Drive (the connected company account's). Read with `FROM projects p JOIN project_members m ON m.project_id = p.id JOIN users u ON u.id = p.created_by`.
pub(crate) const VIEW_COLUMNS: &str = "p.id, p.name, m.archived, (extract(epoch FROM p.created_at) * 1000)::bigint AS created_at,
       GREATEST(p.seq, m.seq) AS seq, p.created_by, u.name AS owner_name, m.access, m.joined_seq,
       (SELECT count(*) FROM project_members o WHERE o.project_id = p.id AND o.user_id <> p.created_by) AS shared_with,
       (SELECT COALESCE(jsonb_agg(jsonb_build_object('by', '', 'by_name', '', 'link', COALESCE(d.link, ''), 'anyone', d.anyone)), '[]'::jsonb)
          FROM drive_projects d JOIN drive_accounts a ON a.id = d.account_id AND a.enabled AND a.company WHERE d.project_id = p.id) AS drive";

/// One row read with `VIEW_COLUMNS`.
#[derive(sqlx::FromRow)]
pub(crate) struct ViewRow {
    pub id: Uuid,
    pub name: String,
    pub archived: bool,
    pub created_at: i64,
    pub seq: i64,
    pub created_by: Uuid,
    pub owner_name: String,
    pub access: String,
    pub joined_seq: i64,
    pub shared_with: i64,
    /// The project's folder in the team's Google Drive (`drive/company.rs`), as a JSON list of one entry at most.
    pub drive: serde_json::Value,
}

impl ViewRow {
    pub(crate) fn view(self) -> ProjectView {
        ProjectView {
            id: self.id.to_string(),
            name: self.name,
            archived: self.archived,
            created_at: self.created_at,
            seq: self.seq,
            created_by: self.created_by.to_string(),
            owner_name: self.owner_name,
            access: self.access,
            joined: self.joined_seq,
            shared_with: u32::try_from(self.shared_with).unwrap_or(0),
            drive: serde_json::from_value(self.drive).unwrap_or_default(),
        }
    }
}

/// The project as `user` sees it: their own archive flag and access, the later of the project's and their
/// membership's `seq`, and who made it (the id and the name).
pub async fn project_view(db: &PgPool, project: Uuid, user: Uuid) -> Result<ProjectView, ApiError> {
    let row: Option<ViewRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VIEW_COLUMNS}
           FROM projects p JOIN project_members m ON m.project_id = p.id JOIN users u ON u.id = p.created_by
          WHERE p.id = $1 AND m.user_id = $2"
    )))
    .bind(project)
    .bind(user)
    .fetch_optional(db)
    .await?;
    match row {
        Some(row) => Ok(row.view()),
        None => {
            require_member(db, project, user).await?;
            Err(ApiError::internal())
        }
    }
}

pub async fn create(State(st): State<AppState>, auth: Auth, Json(body): Json<NewProjectBody>) -> Result<(StatusCode, Json<ProjectView>), ApiError> {
    let name = clean_name(&body.name)?;
    let wanted = name.to_lowercase();
    let mut tx = st.db.begin().await?;
    // One create per maker at a time, so two requests for one name cannot both pass the check below.
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2))")
        .bind(NAME_LOCK_CLASS)
        .bind(auth.user_id.to_string())
        .execute(&mut *tx)
        .await?;
    // only the projects this person made: a project someone shared with them may have the same name (and a new
    // project must never be taken for it)
    let mine: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT p.id, p.name FROM projects p JOIN project_members m ON m.project_id = p.id WHERE m.user_id = $1 AND p.created_by = $1",
    )
    .bind(auth.user_id)
            .fetch_all(&mut *tx)
            .await?;
    if let Some((id, _)) = mine.into_iter().find(|(_, n)| n.to_lowercase() == wanted) {
        return Err(name_taken(id));
    }
    let id: Uuid = sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ($1, $2) RETURNING id")
        .bind(&name)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO project_members (project_id, user_id) VALUES ($1, $2)").bind(id).bind(auth.user_id).execute(&mut *tx).await?;
    tx.commit().await?;
    audit_by(&st.db, &auth, "project_created", &id.to_string(), json!({"name": name})).await;
    Ok((StatusCode::CREATED, Json(project_view(&st.db, id, auth.user_id).await?)))
}

pub async fn patch(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, Json(body): Json<PatchProjectBody>) -> Result<Json<ProjectView>, ApiError> {
    let id: Uuid = id.parse().map_err(|_| ApiError::not_found())?;
    let mut tx = st.db.begin().await?;
    // a PATCH may write the project row and the member row: the seq lock first, before either row is locked, also for
    // an archive-only PATCH (it would otherwise hold the member row while waiting for this lock)
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let maker: Option<Uuid> = sqlx::query_scalar("SELECT created_by FROM projects WHERE id = $1").bind(id).fetch_optional(&mut *tx).await?;
    let maker = maker.ok_or_else(ApiError::not_found)?;
    require_member(&mut *tx, id, auth.user_id).await?;
    let renamed = match &body.name {
        Some(raw) => {
            let name = clean_name(raw)?;
            if maker != auth.user_id && auth.role < Role::Manager {
                return Err(not_owner());
            }
            // like a new project: its maker has no other project of that name (large and small letters are the same)
            let other: Option<Uuid> = sqlx::query_scalar("SELECT id FROM projects WHERE created_by = $1 AND id <> $2 AND lower(name) = lower($3) LIMIT 1")
                .bind(maker)
                .bind(id)
                .bind(&name)
                .fetch_optional(&mut *tx)
                .await?;
            if let Some(other) = other {
                return Err(name_taken(other));
            }
            sqlx::query("UPDATE projects SET name = $2 WHERE id = $1").bind(id).bind(&name).execute(&mut *tx).await?;
            Some(name)
        }
        None => None,
    };
    if let Some(archived) = body.archived {
        sqlx::query("UPDATE project_members SET archived = $3 WHERE project_id = $1 AND user_id = $2")
            .bind(id)
            .bind(auth.user_id)
            .bind(archived)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if let Some(name) = renamed {
        audit_by(&st.db, &auth, "project_renamed", &id.to_string(), json!({"name": name})).await;
    }
    if let Some(archived) = body.archived {
        audit_by(&st.db, &auth, "project_archived", &id.to_string(), json!({"archived": archived})).await;
    }
    Ok(Json(project_view(&st.db, id, auth.user_id).await?))
}
