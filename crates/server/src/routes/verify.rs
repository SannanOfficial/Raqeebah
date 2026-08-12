use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use uuid::Uuid;

use crate::ServerState;
use crate::admin::require_admin;
use crate::error::ApiResult;
use crate::verify::{self, AuditVerificationReport, VerificationReport};

pub async fn verify_service(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Path(service_id): Path<Uuid>,
) -> ApiResult<Json<VerificationReport>> {
    require_admin(&state, &headers)?;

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
    headers: HeaderMap,
) -> ApiResult<Json<AuditVerificationReport>> {
    require_admin(&state, &headers)?;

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
