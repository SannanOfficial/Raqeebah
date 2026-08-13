use crate::ServerState;
use crate::audit::{self, AuditAction, AuditEntry};
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::sessions;
use crate::users::{self, Action, Role, User, require};
use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct CreateUserRequest {
    pub email: String,
    pub password: String,
    pub role: Role,
}

#[derive(Serialize)]
pub struct UserRecord {
    pub id: Uuid,
    pub email: String,
    pub role: Role,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct UpdateRoleRequest {
    pub role: Role,
}

#[derive(Deserialize)]
pub struct MembershipRequest {
    pub project_id: Uuid,
}

fn can_act_on(actor: Role, target: Role) -> bool {
    match actor {
        Role::Superadmin => !matches!(target, Role::Superadmin),
        Role::Admin => matches!(target, Role::Viewer),
        Role::Viewer => false,
    }
}

async fn load_user(state: &ServerState, id: Uuid) -> ApiResult<(Uuid, String, Role)> {
    let row: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, email, role FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;

    let (id, email, role) = row.ok_or(ApiError::NotFound("user"))?;

    let role = Role::parse(&role)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("unknown role in database: {role}")))?;

    Ok((id, email, role))
}

pub async fn list(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
) -> ApiResult<Json<Vec<UserRecord>>> {
    require(actor.role, Action::ManageUsers)?;

    let rows: Vec<(Uuid, String, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, email, role, created_at FROM users ORDER BY created_at")
            .fetch_all(&state.db)
            .await?;

    let users = rows
        .into_iter()
        .filter_map(|(id, email, role, created_at)| {
            Role::parse(&role).map(|role| UserRecord {
                id,
                email,
                role,
                created_at,
            })
        })
        .collect();

    Ok(Json(users))
}

pub async fn create(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Json(body): Json<CreateUserRequest>,
) -> ApiResult<Json<UserRecord>> {
    require(actor.role, Action::ManageUsers)?;

    if body.role == Role::Superadmin {
        return Err(ApiError::Forbidden);
    }

    if !can_act_on(actor.role, body.role) {
        return Err(ApiError::Forbidden);
    }

    let id = users::create_user(&state.db, &body.email, &body.password, body.role).await?;

    record_audit(
        &state,
        &actor,
        AuditAction::CreateUser,
        id.to_string(),
        serde_json::json!({ "email": body.email.trim().to_lowercase(), "role": body.role }),
    )
    .await?;

    let (id, email, role) = load_user(&state, id).await?;

    Ok(Json(UserRecord {
        id,
        email,
        role,
        created_at: Utc::now(),
    }))
}

pub async fn update_role(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateRoleRequest>,
) -> ApiResult<Json<UserRecord>> {
    require(actor.role, Action::ManageUsers)?;

    if body.role == Role::Superadmin {
        return Err(ApiError::Forbidden);
    }

    let (target_id, target_email, target_role) = load_user(&state, user_id).await?;

    if !can_act_on(actor.role, target_role) || !can_act_on(actor.role, body.role) {
        return Err(ApiError::Forbidden);
    }

    sqlx::query("UPDATE users SET role = $1, updated_at = now() WHERE id = $2")
        .bind(body.role.as_str())
        .bind(target_id)
        .execute(&state.db)
        .await?;

    let ended = sessions::destroy_all_for_user(&state.db, target_id).await?;

    record_audit(
        &state,
        &actor,
        AuditAction::UpdateRole,
        target_id.to_string(),
        serde_json::json!({
            "email": target_email,
            "from": target_role,
            "to": body.role,
            "sessions_ended": ended,
        }),
    )
    .await?;

    Ok(Json(UserRecord {
        id: target_id,
        email: target_email,
        role: body.role,
        created_at: Utc::now(),
    }))
}

pub async fn delete(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(user_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require(actor.role, Action::ManageUsers)?;

    if actor.id == user_id {
        return Err(ApiError::BadRequest(
            "you cannot delete your own account".into(),
        ));
    }

    let (target_id, target_email, target_role) = load_user(&state, user_id).await?;

    if !can_act_on(actor.role, target_role) {
        return Err(ApiError::Forbidden);
    }

    // One transaction, so the deletion and the record of it cannot come apart.
    // The audit entries this user already wrote keep both their actor id and
    // actor_email: user_id carries no foreign key, precisely so that deleting
    // an account cannot rewrite a hashed column.
    let mut tx = state.db.begin().await?;

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(target_id)
        .execute(&mut *tx)
        .await?;

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::DeleteUser,
            target_id: target_id.to_string(),
            details: serde_json::json!({ "email": target_email, "role": target_role }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn add_membership(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(user_id): Path<Uuid>,
    Json(body): Json<MembershipRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    require(actor.role, Action::ManageUsers)?;

    let (target_id, target_email, target_role) = load_user(&state, user_id).await?;

    if target_role != Role::Viewer {
        return Err(ApiError::BadRequest(
            "memberships apply to viewers only; admins see every project".into(),
        ));
    }

    if !can_act_on(actor.role, target_role) {
        return Err(ApiError::Forbidden);
    }

    let project: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM projects WHERE id = $1")
            .bind(body.project_id)
            .fetch_optional(&state.db)
            .await?;

    let (project_id, project_name) = project.ok_or(ApiError::NotFound("project"))?;

    sqlx::query(
        "INSERT INTO project_memberships (user_id, project_id) VALUES ($1, $2) \
         ON CONFLICT DO NOTHING",
    )
    .bind(target_id)
    .bind(project_id)
    .execute(&state.db)
    .await?;

    record_audit(
        &state,
        &actor,
        AuditAction::GrantMembership,
        target_id.to_string(),
        serde_json::json!({ "email": target_email, "project": project_name }),
    )
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn remove_membership(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path((user_id, project_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<serde_json::Value>> {
    require(actor.role, Action::ManageUsers)?;

    let (target_id, target_email, target_role) = load_user(&state, user_id).await?;

    if !can_act_on(actor.role, target_role) {
        return Err(ApiError::Forbidden);
    }

    sqlx::query("DELETE FROM project_memberships WHERE user_id = $1 AND project_id = $2")
        .bind(target_id)
        .bind(project_id)
        .execute(&state.db)
        .await?;

    record_audit(
        &state,
        &actor,
        AuditAction::RevokeMembership,
        target_id.to_string(),
        serde_json::json!({ "email": target_email, "project_id": project_id }),
    )
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn revoke_sessions(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(user_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require(actor.role, Action::ManageUsers)?;

    let (target_id, target_email, target_role) = load_user(&state, user_id).await?;

    if !can_act_on(actor.role, target_role) {
        return Err(ApiError::Forbidden);
    }

    let ended = sessions::destroy_all_for_user(&state.db, target_id).await?;

    record_audit(
        &state,
        &actor,
        AuditAction::RevokeSessions,
        target_id.to_string(),
        serde_json::json!({ "email": target_email, "sessions_ended": ended }),
    )
    .await?;

    Ok(Json(
        serde_json::json!({ "ok": true, "sessions_ended": ended }),
    ))
}

async fn record_audit(
    state: &ServerState,
    actor: &User,
    action: AuditAction,
    target_id: String,
    details: serde_json::Value,
) -> ApiResult<()> {
    let mut tx = state.db.begin().await?;

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action,
            target_id,
            details,
        },
    )
    .await?;

    tx.commit().await?;
    state.signer_worker.notify_audit(outcome.sequence_number);

    Ok(())
}
