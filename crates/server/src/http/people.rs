//! The People screen (managers and admins only): `GET /v1/admin/people` lists everyone with what they spent and the
//! team's totals and the open invites; `PATCH /v1/admin/people/{id}` changes a person's name, key, role or switch.
//! Editors get 403 before anything else is looked at.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::admin::{clean_name, disable_user_as, enable_user_as};
use crate::auth::{audit_by, forbidden, Auth, Role};
use crate::error::ApiError;
use crate::http::object_body;
use crate::spend::{self, By, Spent};
use crate::AppState;

fn no_person() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no such person.")
}

pub fn no_such_key() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "no_such_key", "There is no such key.")
}

fn bad_role() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_role", "The role must be editor or manager.")
}

fn not_yourself() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "not_yourself", "You cannot switch yourself off.")
}

fn admin_untouchable() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "forbidden", "An admin is changed on the server, not here.")
}

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

#[derive(sqlx::FromRow)]
struct PersonRow {
    id: Uuid,
    name: String,
    email: String,
    role: String,
    disabled: bool,
    key_id: Option<Uuid>,
    key_label: Option<String>,
    last_active_at: Option<i64>,
    has_password: bool,
    has_google: bool,
    /// The person's reset link that can still be used, if one is: its id, when it was made and when it stops working.
    reset_id: Option<Uuid>,
    reset_created_at: Option<i64>,
    reset_expires_at: Option<i64>,
}

/// Everyone (or the one person `only`), sorted by name whatever the case of its letters.
async fn rows(st: &AppState, only: Option<Uuid>) -> Result<Vec<PersonRow>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.role, u.disabled, u.provider_account_id AS key_id, a.label AS key_label,
                u.password_hash IS NOT NULL AS has_password, u.google_sub IS NOT NULL AS has_google,
                (SELECT (extract(epoch FROM max(g.created_at)) * 1000)::bigint FROM generations g WHERE g.user_id = u.id) AS last_active_at,
                pr.id AS reset_id, pr.created_at AS reset_created_at, pr.expires_at AS reset_expires_at
           FROM users u LEFT JOIN provider_accounts a ON a.id = u.provider_account_id
           LEFT JOIN LATERAL (
                SELECT r.id, (extract(epoch FROM r.created_at) * 1000)::bigint AS created_at, (extract(epoch FROM r.expires_at) * 1000)::bigint AS expires_at
                  FROM password_resets r
                 WHERE r.user_id = u.id AND r.used_at IS NULL AND r.revoked_at IS NULL AND r.expires_at > now()
                 ORDER BY r.created_at DESC LIMIT 1) pr ON true
          WHERE $1::uuid IS NULL OR u.id = $1
          ORDER BY lower(u.name), lower(u.email), u.id",
    )
    .bind(only)
    .fetch_all(&st.db)
    .await?)
}

/// A person as the People screen shows them: `key_id` null is the team default, `last_active_at` their newest
/// generation (null when none); money in USD rounded to cents. `signs_in_with` is `google` (they signed in with Google
/// and have no password), `password` (never with Google) or `google_or_password` (both). `reset_link` is the person's
/// reset link that can still be used (`{id, created_at, expires_at}`, never the link itself), or null.
fn person_json(p: &PersonRow, spent: Spent) -> Value {
    let signs_in_with = match (p.has_google, p.has_password) {
        (true, false) => "google",
        (true, true) => "google_or_password",
        (false, _) => "password",
    };
    let mut v = json!({
        "id": p.id.to_string(), "name": p.name, "email": p.email, "role": p.role, "disabled": p.disabled,
        "signs_in_with": signs_in_with,
        "reset_link": p.reset_id.map(|id| json!({"id": id.to_string(), "created_at": p.reset_created_at, "expires_at": p.reset_expires_at})),
        "key_id": p.key_id.map(|k| k.to_string()), "key_label": p.key_label,
        "videos_today": spent.videos_today, "videos_total": spent.videos_total, "last_active_at": p.last_active_at,
    });
    if let (Value::Object(out), Value::Object(money)) = (&mut v, spent.money()) {
        out.extend(money);
    }
    v
}

/// Which keys the app of each person (or of the one person `only`) was handed in the last 30 days, from the audit rows
/// `key_handed_out` (making on the laptop: a person's app sends its requests itself, with the key the server hands it
/// for each one). Per person, the newest first: `{key_id, label, last_at, times}`; the label is the key's name now.
/// Never the key. When a person leaves, these are the keys to replace.
async fn keys_handed(st: &AppState, only: Option<Uuid>) -> Result<std::collections::HashMap<Uuid, Vec<Value>>, ApiError> {
    let rows: Vec<(Uuid, String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT l.user_id, l.detail->>'key', COALESCE(max(a.label), max(l.detail->>'label')),
                (extract(epoch FROM max(l.at)) * 1000)::bigint, count(*)
           FROM audit_log l LEFT JOIN provider_accounts a ON a.id::text = l.detail->>'key'
          WHERE l.action = 'key_handed_out' AND l.at > now() - interval '30 days' AND l.user_id IS NOT NULL
            AND l.detail->>'key' IS NOT NULL AND ($1::uuid IS NULL OR l.user_id = $1)
          GROUP BY l.user_id, l.detail->>'key'
          ORDER BY max(l.at) DESC",
    )
    .bind(only)
    .fetch_all(&st.db)
    .await?;
    let mut out: std::collections::HashMap<Uuid, Vec<Value>> = std::collections::HashMap::new();
    for (user, key, label, last_at, times) in rows {
        out.entry(user).or_default().push(json!({"key_id": key, "label": label, "last_at": last_at, "times": times}));
    }
    Ok(out)
}

/// A person's view with the keys their app was handed.
fn with_keys(mut person: Value, keys: Option<Vec<Value>>) -> Value {
    person["keys_handed"] = Value::Array(keys.unwrap_or_default());
    person
}

/// One person's view, after a change.
async fn person_view(st: &AppState, id: Uuid) -> Result<Value, ApiError> {
    let row = rows(st, Some(id)).await?.into_iter().next().ok_or_else(no_person)?;
    let spent = spend::by(&st.db, &st.cfg.budget_tz, By::Person).await?.remove(&id).unwrap_or_default();
    let keys = keys_handed(st, Some(id)).await?.remove(&id);
    Ok(with_keys(person_json(&row, spent), keys))
}

/// `GET /v1/admin/people` -> `{team, people, invites}`: the team's four figures, everyone with theirs, and the invites
/// that can still be used, newest first. Each person also has `keys_handed`: the keys their app was handed in the last
/// 30 days (`{key_id, label, last_at, times}`, never a key), so that a manager knows which keys to replace when a person
/// leaves.
pub async fn list(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let tz = st.cfg.budget_tz.as_str();
    let mut spent = spend::by(&st.db, tz, By::Person).await?;
    let mut handed = keys_handed(&st, None).await?;
    let people: Vec<Value> = rows(&st, None).await?.iter().map(|p| with_keys(person_json(p, spent.remove(&p.id).unwrap_or_default()), handed.remove(&p.id))).collect();
    let team = spend::team(&st.db, tz).await?.money();
    // `wrong_google`: the newest Google address someone tried to use this invite with and was refused for
    let invites: Vec<(Uuid, Option<String>, String, String, i64, i64, Option<String>)> = sqlx::query_as(
        "SELECT i.id, i.name, i.email, i.role, (extract(epoch FROM i.created_at) * 1000)::bigint, (extract(epoch FROM i.expires_at) * 1000)::bigint,
                (SELECT l.detail->>'google_email' FROM audit_log l
                  WHERE l.action = 'invite_wrong_google' AND l.detail->>'invite' = i.id::text ORDER BY l.id DESC LIMIT 1)
           FROM invites i
          WHERE i.used_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
            AND NOT EXISTS (SELECT 1 FROM users u WHERE lower(u.email) = lower(i.email))
          ORDER BY i.created_at DESC, i.id",
    )
    .fetch_all(&st.db)
    .await?;
    let invites: Vec<Value> = invites
        .into_iter()
        .map(|(id, name, email, role, created_at, expires_at, wrong_google)| {
            json!({"id": id.to_string(), "name": name, "email": email, "role": role, "created_at": created_at, "expires_at": expires_at, "wrong_google": wrong_google})
        })
        .collect();
    Ok(Json(json!({"team": team, "people": people, "invites": invites})))
}

/// What a `PATCH` asks for; `None` where the body says nothing.
struct Change {
    name: Option<String>,
    /// `Some(None)`: back on the team default.
    key: Option<Option<Uuid>>,
    disabled: Option<bool>,
    role: Option<Role>,
}

impl Change {
    fn read(fields: &Map<String, Value>) -> Result<Change, ApiError> {
        let name = match fields.get("name") {
            None => None,
            Some(Value::String(s)) => Some(clean_name(s)?),
            Some(_) => return Err(crate::admin::bad_name()),
        };
        let key = match fields.get("key_id") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) => Some(Some(s.trim().parse::<Uuid>().map_err(|_| no_such_key())?)),
            Some(_) => return Err(no_such_key()),
        };
        let disabled = match fields.get("disabled") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(bad_request("disabled must be true or false.")),
        };
        let role = match fields.get("role") {
            None => None,
            Some(Value::String(s)) if s == "editor" => Some(Role::Editor),
            Some(Value::String(s)) if s == "manager" => Some(Role::Manager),
            Some(_) => return Err(bad_role()),
        };
        Ok(Change { name, key, disabled, role })
    }

    fn is_empty(&self) -> bool {
        self.name.is_none() && self.key.is_none() && self.disabled.is_none() && self.role.is_none()
    }
}

/// `PATCH /v1/admin/people/{id}` `{name?, key_id?, disabled?, role?}` -> the person. Managers and admins change the
/// name, key and switch of editors and managers; only an admin changes a role (between editor and manager); an
/// admin's row is changed by an admin only, and only its name and key (403 for anything else). Nobody switches
/// themselves off (409 `not_yourself`). `disabled: true` is
/// `takes-server user disable` (sessions and agent tokens end, unsent requests cancelled with their holds released, open
/// streams end), `false` is `user enable`. 404 `no_such_key` for an unknown key. Each change is an audit row naming the
/// caller; asking for what already is changes and writes nothing.
pub async fn patch(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let id: Uuid = id.parse().map_err(|_| no_person())?;
    let current: Option<(String, String, String, bool, Option<Uuid>)> =
        sqlx::query_as("SELECT email, name, role, disabled, provider_account_id FROM users WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    let (email, name, role, disabled, key) = current.ok_or_else(no_person)?;
    let role = Role::parse(&role).ok_or_else(ApiError::internal)?;
    let change = Change::read(&fields)?;
    if change.is_empty() {
        return Ok(Json(person_view(&st, id).await?));
    }
    // An owner's row: only an owner changes it, and only its name and key (never the switch or the role).
    if role == Role::Admin && (auth.role < Role::Admin || change.disabled.is_some() || change.role.is_some()) {
        return Err(admin_untouchable());
    }
    let new_role = change.role.filter(|r| *r != role);
    if new_role.is_some() && auth.role < Role::Admin {
        return Err(forbidden());
    }
    if change.disabled == Some(true) && id == auth.user_id {
        return Err(not_yourself());
    }
    let new_key = match change.key {
        Some(k) if k != key => Some(k),
        _ => None,
    };
    let key_label: Option<String> = match new_key {
        Some(Some(k)) => Some(sqlx::query_scalar("SELECT label FROM provider_accounts WHERE id = $1 AND removed_at IS NULL AND provider <> 'flow'").bind(k).fetch_optional(&st.db).await?.ok_or_else(no_such_key)?),
        _ => None,
    };
    let new_name = change.name.filter(|n| *n != name);

    if new_name.is_some() || new_key.is_some() || new_role.is_some() {
        sqlx::query(
            "UPDATE users SET name = COALESCE($2, name), provider_account_id = CASE WHEN $3 THEN $4 ELSE provider_account_id END,
                    role = COALESCE($5, role)
              WHERE id = $1",
        )
        .bind(id)
        .bind(&new_name)
        .bind(new_key.is_some())
        .bind(new_key.flatten())
        .bind(new_role.map(Role::as_str))
        .execute(&st.db)
        .await
        .map_err(|e| match &e {
            // the key was removed meanwhile
            sqlx::Error::Database(d) if d.is_foreign_key_violation() => no_such_key(),
            _ => e.into(),
        })?;
    }
    let user = id.to_string();
    if let Some(to) = &new_name {
        audit_by(&st.db, &auth, "person_renamed", &email, json!({"user": user, "from": name, "to": to})).await;
    }
    if let Some(k) = new_key {
        audit_by(&st.db, &auth, "person_key_set", &email, json!({"user": user, "key": k.map(|k| k.to_string()), "label": key_label})).await;
    }
    if let Some(to) = new_role {
        audit_by(&st.db, &auth, "person_role_set", &email, json!({"user": user, "from": role.as_str(), "to": to.as_str()})).await;
    }
    match change.disabled {
        Some(true) if !disabled => {
            disable_user_as(&st.db, &email, Some(&auth)).await?;
        }
        Some(false) if disabled => enable_user_as(&st.db, &email, Some(&auth)).await?,
        _ => {}
    }
    Ok(Json(person_view(&st, id).await?))
}
