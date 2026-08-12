use crate::ServerState;
use crate::auth::{Authenticated, sees_all_projects};
use crate::error::ApiResult;
use crate::users::{Action, require};
use axum::Json;
use axum::extract::State;
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

#[derive(Serialize)]
pub struct ProjectRecord {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    /// Includes revoked services, so the count matches what the services page
    /// lists rather than silently disagreeing with it.
    pub service_count: i64,
}

/// Lists the projects the caller may read.
///
/// Every other read endpoint requires a `project_id` the caller has no way to
/// discover — this is where they come from.
///
/// Scoping is in the SQL rather than a filter applied afterwards: admins and
/// superadmins select every project, viewers join through
/// `project_memberships`. A viewer therefore cannot learn that a project they
/// are not a member of exists, which matches the deliberate 404 the other
/// endpoints return for the same case.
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
