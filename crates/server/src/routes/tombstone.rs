use crate::ServerState;
use crate::audit::{self, AuditAction, AuditEntry};
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct TombstoneRequest {
    // Required
    pub reason: String,
}

#[derive(Serialize)]
pub struct TombstoneResponse {
    pub event_id: Uuid,
    pub sequence_number: i64,
    pub audit_sequence_number: i64,
}

/// Destroys an event's content while preserving its place in the chain.
///
/// This is the erasure path: the message and its salt are wiped, so the
/// content cannot be recovered or checked against a guess. What survives is
/// the content hash, which keeps the chain verifiable.
pub async fn tombstone_event(
    State(state): State<ServerState>,
    Authenticated(actor): Authenticated,
    Path(event_id): Path<Uuid>,
    Json(body): Json<TombstoneRequest>,
) -> ApiResult<Json<TombstoneResponse>> {
    require(actor.role, Action::TombstoneEvent)?;

    let reason = body.reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest("a reason is required".into()));
    }

    let row: Option<(DateTime<Utc>, i64, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT timestamp, sequence_number, content_salt FROM events WHERE id = $1")
            .bind(event_id)
            .fetch_optional(&state.db)
            .await?;

    let (event_ts, sequence_number, content_salt) = row.ok_or(ApiError::NotFound("event"))?;

    if content_salt.is_none() {
        return Err(ApiError::BadRequest(
            "this event has already been tombstoned".into(),
        ));
    }

    let mut tx = state.db.begin().await?;

    let entry = AuditEntry {
        actor_id: Some(actor.id),
        actor_email: Some(actor.email.clone()),
        action: AuditAction::TombstoneEvent,
        target_id: event_id.to_string(),
        details: serde_json::json!({ "reason": reason }),
    };

    let (audit_sequence, content_hash, chain_hash) = audit::next_position(&mut tx, &entry).await?;

    sqlx::query("SELECT tombstone_event($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(event_id)
        .bind(event_ts)
        .bind(actor.id)
        .bind(&actor.email)
        .bind(reason)
        .bind(audit_sequence)
        .bind(&content_hash)
        .bind(&chain_hash)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    state.signer_worker.notify_audit(audit_sequence);

    tracing::warn!(
        %event_id,
        sequence_number,
        actor = %actor.email,
        reason,
        "event tombstoned"
    );

    Ok(Json(TombstoneResponse {
        event_id,
        sequence_number,
        audit_sequence_number: audit_sequence,
    }))
}
