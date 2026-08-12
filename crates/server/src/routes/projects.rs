use crate::ServerState;
use crate::audit::{self, AuditAction, AuditEntry};
use crate::auth::{Authenticated, sees_all_projects};
use crate::error::{ApiError, ApiResult};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize)]
pub struct ProjectRecord {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub service_count: i64,
}

pub async fn list(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
) -> ApiResult<Json<Vec<ProjectRecord>>> {
    require(user.role, Action::ViewEvents)?;

    let rows: Vec<(Uuid, String, DateTime<Utc>, i64)> = if sees_all_projects(user.role) {
        sqlx::query_as(
            "SELECT p.id, p.name, p.created_at, count(s.id) AS service_count \
               FROM projects p \
               LEFT JOIN services s ON s.project_id = p.id \
              GROUP BY p.id, p.name, p.created_at \
              ORDER BY p.name",
        )
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as(
            "SELECT p.id, p.name, p.created_at, count(s.id) AS service_count \
               FROM projects p \
               JOIN project_memberships m \
                 ON m.project_id = p.id AND m.user_id = $1 \
               LEFT JOIN services s ON s.project_id = p.id \
              GROUP BY p.id, p.name, p.created_at \
              ORDER BY p.name",
        )
        .bind(user.id)
        .fetch_all(&state.db)
        .await?
    };

    let projects = rows
        .into_iter()
        .map(|(id, name, created_at, service_count)| ProjectRecord {
            id,
            name,
            created_at,
            service_count,
        })
        .collect();

    Ok(Json(projects))
}

#[derive(Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
}

pub async fn create(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Json(body): Json<CreateProjectRequest>,
) -> ApiResult<Json<ProjectRecord>> {
    require(actor.role, Action::CreateProject)?;

    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::BadRequest("a project name is required".into()));
    }

    let mut tx = state.db.begin().await?;

    let created: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "INSERT INTO projects (name) VALUES ($1) \
         ON CONFLICT (name) DO NOTHING \
         RETURNING id, created_at",
    )
    .bind(name)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((id, created_at)) = created else {
        return Err(ApiError::BadRequest(format!(
            "a project named '{name}' already exists"
        )));
    };

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::CreateProject,
            target_id: id.to_string(),
            details: serde_json::json!({ "name": name }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    tracing::info!(%id, name, actor = %actor.email, "project created");

    Ok(Json(ProjectRecord {
        id,
        name: name.to_string(),
        created_at,
        service_count: 0,
    }))
}

#[derive(Serialize)]
pub struct DeleteProjectResponse {
    pub project_id: Uuid,
    pub name: String,
    pub services_deleted: i64,
}

pub async fn delete(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(project_id): Path<Uuid>,
) -> ApiResult<Json<DeleteProjectResponse>> {
    require(actor.role, Action::DeleteProject)?;

    let project: Option<(String,)> = sqlx::query_as("SELECT name FROM projects WHERE id = $1")
        .bind(project_id)
        .fetch_optional(&state.db)
        .await?;

    let (name,) = project.ok_or(ApiError::NotFound("project"))?;

    let services: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, process_name FROM services \
          WHERE project_id = $1 ORDER BY process_name",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;

    let recorded: Option<(String,)> = sqlx::query_as(
        "SELECT s.process_name FROM services s \
          WHERE s.project_id = $1 \
            AND EXISTS (SELECT 1 FROM events e WHERE e.service_id = s.id) \
          LIMIT 1",
    )
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some((process_name,)) = recorded {
        return Err(ApiError::BadRequest(format!(
            "'{process_name}' has recorded events; a project can only be deleted while all of its services are empty"
        )));
    }

    let mut tx = state.db.begin().await?;

    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;

    let names: Vec<&str> = services.iter().map(|(_, n)| n.as_str()).collect();

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::DeleteProject,
            target_id: project_id.to_string(),
            details: serde_json::json!({ "name": name, "services": names }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    tracing::warn!(%project_id, name, actor = %actor.email, "project deleted");

    Ok(Json(DeleteProjectResponse {
        project_id,
        name,
        services_deleted: services.len() as i64,
    }))
}
