use axum::Json;
use axum::extract::{Path, State};
use uuid::Uuid;

use crate::ServerState;
use crate::error::ApiResult;
use crate::verify::{self, VerificationReport};

/// Runs a full chain verification for one service.
pub async fn verify_service(
    State(state): State<ServerState>,
    Path(service_id): Path<Uuid>,
) -> ApiResult<Json<VerificationReport>> {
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
