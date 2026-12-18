//! Sharing a project. Sharing adds a person to the project (a `project_members` row with an access, `edit` or
//! `view`); it never makes a copy. Only the project's maker, a manager or an admin shares, changes an access or takes
//! a share back. Taking back moves the member's row to `project_members_past`: nothing is erased, and what that
//! person made in the project stays where it is (in the project, and in the managers' history).
//!
//! An editor needs names to pick from but never gets the managers' people list: `GET /v1/team` answers the id and the
//! name of the active people, nothing else.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{audit_by, Auth, Role};
use crate::error::ApiError;
use crate::http::batches::resolve_project;
use crate::http::object_body;
use crate::http::projects::SEQ_LOCK;
use crate::AppState;

fn unprocessable(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// `GET /v1/team` (everyone): the people a project can be shared with -> `{people: [{id, name}]}`: every active
/// person but the caller, by name. No email, no role, no spend, no key.
pub async fn team(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM users WHERE NOT disabled AND id <> $1 ORDER BY lower(name), id")
        .bind(auth.user_id)
        .fetch_all(&st.db)
        .await?;
    let people: Vec<Value> = rows.into_iter().map(|(id, name)| json!({"id": id.to_string(), "name": name})).collect();
    Ok(Json(json!({"people": people})))
}

/// What the caller is to a project.
struct Standing {
    maker: Uuid,
    maker_name: String,
    /// The caller's own access (`edit` or `view`); `None`: not in the project.
    access: Option<String>,
    /// The maker, a manager or an admin.
    can_share: bool,
}

/// 404 when there is no such project, and for a person who is neither in it nor a manager (so a project's existence
/// is never told to someone it was not shared with).
async fn standing(db: impl sqlx::PgExecutor<'_>, project: Uuid, auth: &Auth) -> Result<Standing, ApiError> {
    let row: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT p.created_by, u.name, (SELECT m.access FROM project_members m WHERE m.project_id = p.id AND m.user_id = $2)
           FROM projects p JOIN users u ON u.id = p.created_by WHERE p.id = $1",
    )
    .bind(project)
    .bind(auth.user_id)
    .fetch_optional(db)
    .await?;
    let (maker, maker_name, access) = row.ok_or_else(ApiError::not_found)?;
    let manager = auth.role >= Role::Manager;
    if access.is_none() && !manager {
        return Err(ApiError::not_found());
    }
    Ok(Standing { maker, maker_name, access, can_share: maker == auth.user_id || manager })
}

/// 403 `not_yours_to_share` for a member who is not the maker (and not a manager).
fn may_share(s: &Standing) -> Result<(), ApiError> {
    if s.can_share {
        return Ok(());
    }
    Err(ApiError::new(StatusCode::FORBIDDEN, "not_yours_to_share", format!("Only {} or a manager can share this project.", s.maker_name)))
}

/// `{project: {id, short, name}, owner: {id, name}, can_share, access, members: [{id, name, access, owner, added_at,
/// added_by}]}`: who is in the project, its maker first, then in the order they were added. `access` is the caller's
/// own (`null` for a manager who is not in it); `added_by` is the name of who shared it with that person.
async fn sharing_view(db: &PgPool, project: Uuid, s: &Standing) -> Result<Value, ApiError> {
    let (short, name): (String, String) = sqlx::query_as("SELECT short_id, name FROM projects WHERE id = $1").bind(project).fetch_one(db).await?;
    let rows: Vec<(Uuid, String, String, i64, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.name, m.access, (extract(epoch FROM m.added_at) * 1000)::bigint, b.name
           FROM project_members m JOIN users u ON u.id = m.user_id LEFT JOIN users b ON b.id = m.added_by
          WHERE m.project_id = $1
          ORDER BY (u.id = $2) DESC, m.added_at, lower(u.name)",
    )
    .bind(project)
    .bind(s.maker)
    .fetch_all(db)
    .await?;
    let members: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, access, added_at, added_by)| {
            json!({"id": id.to_string(), "name": name, "access": access, "owner": id == s.maker, "added_at": added_at, "added_by": added_by})
        })
        .collect();
    Ok(json!({
        "project": {"id": project.to_string(), "short": short, "name": name},
        "owner": {"id": s.maker.to_string(), "name": s.maker_name},
        "can_share": s.can_share,
        "access": s.access,
        "members": members,
    }))
}

/// `GET /v1/projects/{id}/members` (the id or the short id): who the project is shared with, for the people in it and
/// for managers.
pub async fn members(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let project = resolve_project(&st.db, &id).await?;
    let s = standing(&st.db, project, &auth).await?;
    Ok(Json(sharing_view(&st.db, project, &s).await?))
}

/// The person a share names: an active person who is not the project's maker.
async fn person(db: impl sqlx::PgExecutor<'_>, text: &str, s: &Standing, taking_back: bool) -> Result<(Uuid, String), ApiError> {
    let no_person = || ApiError::new(StatusCode::NOT_FOUND, "no_person", "There is no such person on the team.");
    let id: Uuid = text.trim().parse().map_err(|_| no_person())?;
    let row: Option<(String, bool)> = sqlx::query_as("SELECT name, disabled FROM users WHERE id = $1").bind(id).fetch_optional(db).await?;
    let (name, disabled) = row.ok_or_else(no_person)?;
    if id == s.maker {
        return Err(unprocessable("is_owner", format!("{name} made this project and always has it.")));
    }
    // a person who was switched off can still be taken out of a project
    if disabled && !taking_back {
        return Err(unprocessable("person_off", format!("{name} is switched off and cannot be given a project.")));
    }
    Ok((id, name))
}

/// Every member's feed carries the project again (how many people it is shared with changed).
async fn touch_project(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, project: Uuid) -> Result<(), ApiError> {
    sqlx::query("UPDATE projects SET seq = nextval('change_seq') WHERE id = $1").bind(project).execute(&mut **tx).await?;
    Ok(())
}

/// `PUT /v1/projects/{id}/members/{user}` with `{access: "edit" | "view"}` (the maker, a manager or an admin): shares
/// the project with that person, or changes what they may do -> the answer of `GET .../members`. Sharing again with
/// the same access changes nothing. Audit `project_shared` or `project_share_changed`, naming who did it.
pub async fn put(State(st): State<AppState>, auth: Auth, Path((id, user)): Path<(String, String)>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let project = resolve_project(&st.db, &id).await?;
    let mut tx = st.db.begin().await?;
    // the project's row and a member's row are written: the seq lock first, as `projects::patch` does
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let s = standing(&mut *tx, project, &auth).await?;
    may_share(&s)?;
    let fields = object_body(&body)?;
    let access = match fields.get("access").and_then(Value::as_str).map(str::trim) {
        None => "edit",
        Some("edit") => "edit",
        Some("view") => "view",
        Some(_) => return Err(unprocessable("bad_access", "The access is `edit` or `view`.")),
    };
    let (person_id, person_name) = person(&mut *tx, &user, &s, false).await?;
    let before: Option<String> = sqlx::query_scalar("SELECT access FROM project_members WHERE project_id = $1 AND user_id = $2 FOR UPDATE")
        .bind(project)
        .bind(person_id)
        .fetch_optional(&mut *tx)
        .await?;
    let done: Option<(&str, Value)> = match before.as_deref() {
        Some(old) if old == access => None,
        Some(old) => {
            sqlx::query("UPDATE project_members SET access = $3 WHERE project_id = $1 AND user_id = $2")
                .bind(project)
                .bind(person_id)
                .bind(access)
                .execute(&mut *tx)
                .await?;
            Some(("project_share_changed", json!({"person": person_id.to_string(), "name": person_name, "from": old, "access": access})))
        }
        None => {
            sqlx::query(
                "INSERT INTO project_members (project_id, user_id, access, added_by, joined_seq) VALUES ($1, $2, $3, $4, nextval('change_seq'))",
            )
            .bind(project)
            .bind(person_id)
            .bind(access)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await?;
            Some(("project_shared", json!({"person": person_id.to_string(), "name": person_name, "access": access})))
        }
    };
    if done.is_some() {
        touch_project(&mut tx, project).await?;
    }
    tx.commit().await?;
    if let Some((action, detail)) = done {
        audit_by(&st.db, &auth, action, &project.to_string(), detail).await;
    }
    Ok(Json(sharing_view(&st.db, project, &s).await?))
}

/// `DELETE /v1/projects/{id}/members/{user}` (the maker, a manager or an admin): takes the share back -> the answer of
/// `GET .../members`. The project leaves that person's lists at their next pull. Nothing is erased: the member's row
/// moves to `project_members_past`, and what they made in the project stays. Taking back a share that is not there
/// changes nothing. Audit `project_unshared`, naming who did it.
pub async fn delete(State(st): State<AppState>, auth: Auth, Path((id, user)): Path<(String, String)>) -> Result<Json<Value>, ApiError> {
    let project = resolve_project(&st.db, &id).await?;
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let s = standing(&mut *tx, project, &auth).await?;
    may_share(&s)?;
    let (person_id, person_name) = person(&mut *tx, &user, &s, true).await?;
    let was: Option<(String,)> = sqlx::query_as(
        "WITH gone AS (DELETE FROM project_members WHERE project_id = $1 AND user_id = $2 RETURNING project_id, user_id, access, added_at, added_by)
         INSERT INTO project_members_past (project_id, user_id, access, added_at, added_by, removed_by)
         SELECT project_id, user_id, access, added_at, added_by, $3 FROM gone
         RETURNING access",
    )
    .bind(project)
    .bind(person_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if was.is_some() {
        touch_project(&mut tx, project).await?;
    }
    tx.commit().await?;
    if let Some((access,)) = was {
        audit_by(&st.db, &auth, "project_unshared", &project.to_string(), json!({"person": person_id.to_string(), "name": person_name, "access": access}))
            .await;
    }
    Ok(Json(sharing_view(&st.db, project, &s).await?))
}
