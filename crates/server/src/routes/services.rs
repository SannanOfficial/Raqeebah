use crate::ServerState;
use crate::audit::{self, AuditAction, AuditEntry};
use crate::auth::{Authenticated, AuthenticatedService};
use crate::error::{ApiError, ApiResult};
use crate::keys;
use crate::live::{Notice, NoticeBody};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub project_name: String,
    pub process_name: String,
}

#[derive(Serialize)]
pub struct RegisterResponse {
    pub service_id: Uuid,
    pub project_id: Uuid,
    pub api_key: String,
    pub warning: &'static str,
}

pub async fn register(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Json(body): Json<RegisterRequest>,
) -> ApiResult<Json<RegisterResponse>> {
    require(actor.role, Action::ManageApiKeys)?;

    let project_name = body.project_name.trim();
    let process_name = body.process_name.trim();

    if project_name.is_empty() || process_name.is_empty() {
        return Err(ApiError::BadRequest(
            "project_name and process_name must not be empty".into(),
        ));
    }

    let api_key = keys::generate_api_key();
    let api_key_hash = keys::hash_api_key(&api_key);

    let mut tx = state.db.begin().await?;

    // Upsert rather than insert so registering a second process under an
    // existing project works without a separate project-creation call.
    let (project_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO projects (name) VALUES ($1) \
         ON CONFLICT (name) DO UPDATE SET updated_at = now() \
         RETURNING id",
    )
    .bind(project_name)
    .fetch_one(&mut *tx)
    .await?;

    let existing: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM services WHERE project_id = $1 AND process_name = $2")
            .bind(project_id)
            .bind(process_name)
            .fetch_optional(&mut *tx)
            .await?;

    if existing.is_some() {
        return Err(ApiError::BadRequest(format!(
            "process '{process_name}' is already registered under project '{project_name}'"
        )));
    }

    let (service_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO services (project_id, process_name, api_key_hash) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(project_id)
    .bind(process_name)
    .bind(&api_key_hash)
    .fetch_one(&mut *tx)
    .await?;

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::RegisterService,
            target_id: service_id.to_string(),
            details: serde_json::json!({
                "project_name": project_name,
                "process_name": process_name,
            }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    state.live.publish(Notice {
        project_id,
        service_id,
        body: NoticeBody::ServiceRegistered {
            process_name: process_name.to_string(),
        },
    });

    tracing::info!(
        %service_id,
        %project_id,
        process_name,
        actor = %actor.email,
        "service registered"
    );

    Ok(Json(RegisterResponse {
        service_id,
        project_id,
        api_key,
        warning: "This key is shown once and cannot be recovered. Store it now.",
    }))
}

/// An object, and nothing in it. The signature covers the body, so there must
/// be a body to cover; `{}` is the smallest one that parses.
#[derive(Deserialize)]
pub struct WhoamiRequest {}

#[derive(Serialize)]
pub struct WhoamiResponse {
    pub service_id: Uuid,
    pub project_id: Uuid,
    pub project_name: String,
    pub process_name: String,
}

/// What the server calls this credential.
///
/// Events carry no project or process name — a service is identified by the
/// `x-service-id` header alone. Those names exist only in the sender's own
/// configuration, so a typo at setup time is invisible for the lifetime of the
/// service: every event lands on the right chain, filed under a name nobody
/// can look up. This is the one call that lets a sender check its labels
/// against the server's before it commits them to a config file.
///
/// Read-only. No audit entry, nothing appended to any chain — a credential
/// check is not an administrative act. A revoked key never reaches this
/// handler; the extractor rejects it with `service_revoked` first, which is
/// the more useful answer anyway.
pub async fn whoami(
    State(state): State<ServerState>,
    auth: AuthenticatedService<WhoamiRequest>,
) -> ApiResult<Json<WhoamiResponse>> {
    let (project_name, process_name): (String, String) = sqlx::query_as(
        "SELECT p.name, s.process_name \
           FROM services s JOIN projects p ON p.id = s.project_id \
          WHERE s.id = $1",
    )
    .bind(auth.service_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(WhoamiResponse {
        service_id: auth.service_id,
        project_id: auth.project_id,
        project_name,
        process_name,
    }))
}

#[derive(Serialize)]
pub struct ServiceRecord {
    pub id: Uuid,
    pub process_name: String,
    pub revoked: bool,
    pub created_at: DateTime<Utc>,
    pub has_events: bool,
}

pub async fn list(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(project_id): Path<Uuid>,
) -> ApiResult<Json<Vec<ServiceRecord>>> {
    crate::routes::query::authorise_project(&state, &actor, project_id).await?;

    let rows: Vec<(Uuid, String, bool, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT s.id, s.process_name, s.revoked, s.created_at, \
                EXISTS (SELECT 1 FROM event_rollups r WHERE r.service_id = s.id) \
           FROM services s \
          WHERE s.project_id = $1 ORDER BY s.process_name",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;

    let services = rows
        .into_iter()
        .map(
            |(id, process_name, revoked, created_at, has_events)| ServiceRecord {
                id,
                process_name,
                revoked,
                created_at,
                has_events,
            },
        )
        .collect();

    Ok(Json(services))
}

#[derive(Deserialize)]
pub struct RevokeRequest {
    pub reason: Option<String>,
}

#[derive(Serialize)]
pub struct RevokeResponse {
    pub service_id: Uuid,
    pub process_name: String,
    pub revoked: bool,
}

pub async fn revoke(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(service_id): Path<Uuid>,
    Json(body): Json<RevokeRequest>,
) -> ApiResult<Json<RevokeResponse>> {
    require(actor.role, Action::RevokeService)?;

    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT process_name, revoked FROM services WHERE id = $1")
            .bind(service_id)
            .fetch_optional(&state.db)
            .await?;

    let (process_name, already_revoked) = row.ok_or(ApiError::NotFound("service"))?;

    if already_revoked {
        return Err(ApiError::BadRequest(
            "this service is already revoked".into(),
        ));
    }

    let mut tx = state.db.begin().await?;

    sqlx::query("UPDATE services SET revoked = TRUE, updated_at = now() WHERE id = $1")
        .bind(service_id)
        .execute(&mut *tx)
        .await?;

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::RevokeService,
            target_id: service_id.to_string(),
            details: serde_json::json!({
                "process_name": process_name,
                "reason": body.reason,
            }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    tracing::warn!(
        %service_id,
        process_name,
        actor = %actor.email,
        "service revoked"
    );

    Ok(Json(RevokeResponse {
        service_id,
        process_name,
        revoked: true,
    }))
}

#[derive(Serialize)]
pub struct DeleteServiceResponse {
    pub service_id: Uuid,
    pub process_name: String,
}

pub async fn delete(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(service_id): Path<Uuid>,
) -> ApiResult<Json<DeleteServiceResponse>> {
    require(actor.role, Action::DeleteService)?;

    let service: Option<(String,)> =
        sqlx::query_as("SELECT process_name FROM services WHERE id = $1")
            .bind(service_id)
            .fetch_optional(&state.db)
            .await?;

    let (process_name,) = service.ok_or(ApiError::NotFound("service"))?;

    let recorded: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM events WHERE service_id = $1 LIMIT 1")
            .bind(service_id)
            .fetch_optional(&state.db)
            .await?;

    if recorded.is_some() {
        return Err(ApiError::BadRequest(format!(
            "'{process_name}' has recorded events and cannot be deleted; revoke it instead"
        )));
    }

    let mut tx = state.db.begin().await?;

    sqlx::query("DELETE FROM services WHERE id = $1")
        .bind(service_id)
        .execute(&mut *tx)
        .await?;

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: Some(actor.id),
            actor_email: Some(actor.email.clone()),
            action: AuditAction::DeleteService,
            target_id: service_id.to_string(),
            details: serde_json::json!({ "process_name": process_name }),
        },
    )
    .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(outcome.sequence_number);

    tracing::warn!(%service_id, process_name, actor = %actor.email, "service deleted");

    Ok(Json(DeleteServiceResponse {
        service_id,
        process_name,
    }))
}
