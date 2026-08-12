use axum::Json;
use axum::extract::{Path, State};
use uuid::Uuid;

use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::routes::query::authorise_project;
use crate::users::{Action, require};
use crate::verify::{self, AuditVerificationReport, VerificationReport};

pub async fn verify_service(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Path(service_id): Path<Uuid>,
) -> ApiResult<Json<VerificationReport>> {
    require(user.role, Action::VerifyChain)?;

    let project: Option<(Uuid,)> = sqlx::query_as("SELECT project_id FROM services WHERE id = $1")
        .bind(service_id)
        .fetch_optional(&state.db)
        .await?;

    let (project_id,) = project.ok_or(ApiError::NotFound("service"))?;

    authorise_project(&state, &user, project_id).await?;

    let report =
        verify::verify_service(&state.db, &state.integrity, &state.signer, service_id).await?;

    if report.verified {
        tracing::info!(%service_id, events = report.events_checked, "chain verified");
    } else {
        tracing::error!(
            %service_id,
            findings = report.findings.len(),
            "chain verification found discrepancies"
        );
    }

    Ok(Json(report))
}

pub async fn verify_audit(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
) -> ApiResult<Json<AuditVerificationReport>> {
    require(user.role, Action::ManageUsers)?;

    let report = verify::verify_audit_log(&state.db, &state.signer).await?;

    if report.verified {
        tracing::info!(entries = report.entries_checked, "audit chain verified");
    } else {
        tracing::error!(
            findings = report.findings.len(),
            "audit chain verification found discrepancies"
        );
    }

    Ok(Json(report))
}
