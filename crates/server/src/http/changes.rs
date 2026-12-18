//! `GET /v1/changes?after=<seq>&limit=<n>`: the caller's rows above a cursor: the projects they are in (their own and
//! the ones shared with them), every generation of those projects (whoever made it), and the projects that are no
//! longer shared with them. A generation its maker removed (`removed_at`) is no longer among the generations: its
//! maker gets it in `removed`, as a whole row (their app lists it under "Removed by me", and they can put it back), and
//! every other member of its project gets its id alone in `hidden` (it leaves their lists). A remove and a put-back
//! give the row a new `seq`, so both are told like any other change.
//!
//! Four lists, one sequence. Each list is read in `seq` order with one row more than the limit; when one has that
//! extra row, the page ends at the smallest "seq of row number `limit`" among the lists that overflowed and every row
//! above it is dropped from all lists. Rows below the cursor are therefore complete in every list, so the next pull
//! (`after` = this cursor) can neither skip nor repeat a row. The `seq` trigger takes one lock until commit, so a row
//! never appears below a cursor after the cursor was handed out.
//!
//! A person who is added to a project later: the project's older generations keep their old `seq`, below that
//! person's cursor, so this feed alone would never send them. The project's view therefore carries `joined` (a number
//! taken when the share was made); an app that meets a `joined` it has not stored reads the feed again from 0, and
//! `after = 0` holds every generation of every project the caller is in.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::Json;
use takes_core::wire::Changes;
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::ApiError;
use crate::http::generations::generation_views;
use crate::http::projects::{ViewRow, VIEW_COLUMNS};
use crate::AppState;

pub const DEFAULT_LIMIT: i64 = 500;
pub const MAX_LIMIT: i64 = 2000;

fn bad_request(message: &str) -> ApiError {
    ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

fn number(q: &HashMap<String, String>, key: &str, default: i64) -> Result<i64, ApiError> {
    match q.get(key) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| bad_request(&format!("`{key}` must be a whole number."))),
    }
}

pub async fn pull(State(st): State<AppState>, auth: Auth, Query(q): Query<HashMap<String, String>>) -> Result<Json<Changes>, ApiError> {
    let after = number(&q, "after", 0)?.max(0);
    let limit = number(&q, "limit", DEFAULT_LIMIT)?.clamp(1, MAX_LIMIT);
    Ok(Json(changes_for(&st, auth.user_id, after, limit).await?))
}

pub async fn changes_for(st: &AppState, user: Uuid, after: i64, limit: i64) -> Result<Changes, ApiError> {
    let fetch = limit + 1;
    // one snapshot for the three lists
    let mut tx = st.db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY").execute(&mut *tx).await?;
    // every generation of the projects the caller is in; a row its maker removed is hidden from every member's lists,
    // this feed included (the row itself stays; managers see it)
    let mut gens: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT g.id, g.seq FROM generations g
          WHERE g.project_id IN (SELECT m.project_id FROM project_members m WHERE m.user_id = $1)
            AND g.seq > $2 AND g.removed_at IS NULL
          ORDER BY g.seq LIMIT $3",
    )
    .bind(user)
    .bind(after)
    .bind(fetch)
    .fetch_all(&mut *tx)
    .await?;
    // the removed ones of those projects: (id, seq, the caller made it)
    let mut removed: Vec<(Uuid, i64, bool)> = sqlx::query_as(
        "SELECT g.id, g.seq, g.user_id = $1 FROM generations g
          WHERE g.project_id IN (SELECT m.project_id FROM project_members m WHERE m.user_id = $1)
            AND g.seq > $2 AND g.removed_at IS NOT NULL
          ORDER BY g.seq LIMIT $3",
    )
    .bind(user)
    .bind(after)
    .bind(fetch)
    .fetch_all(&mut *tx)
    .await?;
    let mut projs: Vec<ViewRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VIEW_COLUMNS}
           FROM projects p JOIN project_members m ON m.project_id = p.id JOIN users u ON u.id = p.created_by
          WHERE m.user_id = $1 AND GREATEST(p.seq, m.seq) > $2
          ORDER BY GREATEST(p.seq, m.seq) LIMIT $3"
    )))
    .bind(user)
    .bind(after)
    .bind(fetch)
    .fetch_all(&mut *tx)
    .await?;
    // shares that were taken back since the cursor, unless the person is in the project again
    let mut gone: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT x.project_id, max(x.seq) FROM project_members_past x
          WHERE x.user_id = $1 AND x.seq > $2
            AND NOT EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = x.project_id AND m.user_id = $1)
          GROUP BY x.project_id ORDER BY max(x.seq) LIMIT $3",
    )
    .bind(user)
    .bind(after)
    .bind(fetch)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;

    let limit = limit as usize;
    let mut overflow: Vec<i64> = Vec::new();
    if gens.len() > limit {
        overflow.push(gens[limit - 1].1);
    }
    if projs.len() > limit {
        overflow.push(projs[limit - 1].seq);
    }
    if gone.len() > limit {
        overflow.push(gone[limit - 1].1);
    }
    if removed.len() > limit {
        overflow.push(removed[limit - 1].1);
    }
    let (more, cursor) = match overflow.iter().min() {
        Some(&cursor) => {
            gens.retain(|g| g.1 <= cursor);
            projs.retain(|p| p.seq <= cursor);
            gone.retain(|x| x.1 <= cursor);
            removed.retain(|r| r.1 <= cursor);
            (true, cursor)
        }
        None => (
            false,
            gens.iter().map(|g| g.1).chain(projs.iter().map(|p| p.seq)).chain(gone.iter().map(|x| x.1)).chain(removed.iter().map(|r| r.1)).fold(after, i64::max),
        ),
    };

    let ids: Vec<Uuid> = gens.iter().map(|g| g.0).collect();
    let generations = generation_views(&st.db, &ids).await?;
    let projects = projs.into_iter().map(ViewRow::view).collect();
    let gone = gone.into_iter().map(|x| x.0.to_string()).collect();
    // the caller's own removed ones as whole rows; another person's as the id alone
    let own: Vec<Uuid> = removed.iter().filter(|r| r.2).map(|r| r.0).collect();
    let hidden = removed.iter().filter(|r| !r.2).map(|r| r.0.to_string()).collect();
    let removed = generation_views(&st.db, &own).await?;
    Ok(Changes { cursor, more, projects, generations, gone, removed, hidden })
}
